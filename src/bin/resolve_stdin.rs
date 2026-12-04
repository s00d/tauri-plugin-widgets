//! Test oracle for the TypeScript / Swift / Kotlin ports: reads JSON lines
//! `{"config":…, "ctx":{"nowMs","locale","instance","data","state","env","isPreview"}}` from stdin and prints one line
//! per case: `{"resolved", "nextChangeMs", "source"}` computed by `src/resolve.rs`.
//! A case with `"board": true` also gets the Windows Widgets Board card (`boardCard`, from
//! `adaptive_card::board_card`) and the plain card of `resolved` per size (`sizeCards`);
//! with `"normalize": true` the config is first normalized for Windows, as the host does
//! before a board write (`init-windows --initial` bundles that card, ADR 0008 §1).

use std::io::{BufRead, Write};
use tauri_plugin_widgets::adaptive_card::{board_card, to_adaptive_card_for_size, with_now};
use tauri_plugin_widgets::models::WidgetConfig;
use tauri_plugin_widgets::resolve::{
    merge_data, next_change_ms, resolve, source_request, ResolveContext,
};

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.expect("stdin");
        if line.trim().is_empty() {
            continue;
        }
        let case: serde_json::Value = serde_json::from_str(&line).expect("case json");
        let config = &case["config"];
        let c = &case["ctx"];
        let data = merge_data([config.get("data"), c.get("data")]);
        let state = merge_data([config.get("state"), c.get("state")]);
        let ctx = ResolveContext {
            now_ms: c["nowMs"].as_u64().unwrap_or(0),
            locale: c["locale"].as_str().unwrap_or(""),
            instance: c.get("instance").and_then(serde_json::Value::as_str),
            data: data.as_ref(),
            state: state.as_ref(),
            env: c.get("env"),
            is_preview: c["isPreview"] == true,
        };
        let source = source_request(config, &ctx).map(|s| {
            serde_json::json!({
                "url": s.url, "method": s.method, "body": s.body,
                "refreshMinutes": s.refresh_minutes,
                "headers": s.headers.into_iter().collect::<std::collections::BTreeMap<_, _>>(),
            })
        });
        let resolved = resolve(config, &ctx);
        let mut row = serde_json::json!({
            "nextChangeMs": next_change_ms(config, ctx.now_ms),
            "source": source,
        });
        if case["board"] == true {
            let mut cfg: WidgetConfig = serde_json::from_value(config.clone()).expect("config");
            if case["normalize"] == true {
                cfg = tauri_plugin_widgets::normalize::normalize(
                    &cfg,
                    tauri_plugin_widgets::capabilities::WidgetPlatform::Windows,
                )
                .config;
            }
            let board = board_card(&cfg, c.get("data"), ctx.now_ms, ctx.locale, ctx.instance)
                .map(|(r, _)| r.card);
            let res: WidgetConfig = serde_json::from_value(resolved.clone()).expect("resolved");
            let sizes: serde_json::Map<_, _> = ["small", "medium", "large"]
                .into_iter()
                .filter_map(|s| {
                    let r = with_now(ctx.now_ms, || to_adaptive_card_for_size(&res, s))?;
                    Some((s.to_string(), r.card))
                })
                .collect();
            row["boardCard"] = board.into();
            row["sizeCards"] = sizes.into();
        }
        row["resolved"] = resolved;
        writeln!(out, "{row}").expect("stdout");
    }
}
