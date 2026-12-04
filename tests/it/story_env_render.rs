//! Story: one config rendered on different surfaces, switching on root `env`.

use serde_json::{json, Value};
use tauri_plugin_widgets::adaptive_card::board_card;
use tauri_plugin_widgets::models::WidgetConfig;
use tauri_plugin_widgets::resolve::{resolve, ResolveContext};

fn render(cfg: &Value, env: Option<&Value>, state: Option<&Value>) -> Vec<Value> {
    let ctx = ResolveContext {
        now_ms: 0,
        locale: "en",
        state,
        env,
        ..Default::default()
    };
    resolve(cfg, &ctx)["small"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.get("content").or_else(|| c.get("isOn")).cloned().unwrap())
        .collect()
}

/// Given a config with a stale branch, a per-family label and a toggle whose `set` names
/// `env`,
/// When it renders without env, then as a fresh small widget, then stale on the medium
/// Lock Screen, then with the toggle's state written, then on the Widgets Board,
/// Then the branch follows `env.isStale`, the label follows `env.family`, the state key
/// `env` written by `set` never shows through the `env` root, and the board renderer fills
/// `env.platform` itself.
#[test]
fn env_switches_branches() {
    let cfg = json!({"small": {"type": "vstack", "children": [
        {"type": "text", "content": "Updating…", "when": {"path": "env.isStale"}},
        {"type": "text", "content": "Fresh", "when": {"not": {"path": "env.isStale"}}},
        {"type": "text", "content": "{{env.family}}/{{env.platform}}"},
        {"type": "toggle", "isOn": false, "bind": {"isOn": "env.isFullscreen"}, "set": {"env": "$toggle"}}
    ]}});

    // No env (an old renderer): every key is missing, so falsey.
    assert_eq!(
        render(&cfg, None, None),
        [json!("Fresh"), json!("/"), json!(false)]
    );

    let fresh = json!({"isStale": false, "family": "small", "platform": "ios"});
    assert_eq!(
        render(&cfg, Some(&fresh), None),
        [json!("Fresh"), json!("small/ios"), json!(false)]
    );

    let stale =
        json!({"isStale": true, "family": "medium", "platform": "ios", "isFullscreen": true});
    assert_eq!(
        render(&cfg, Some(&stale), None),
        [json!("Updating…"), json!("medium/ios"), json!(true)]
    );

    // The toggle's `set` wrote state `env`; the root stays the renderer's.
    let state = json!({"env": {"isStale": false, "family": "large"}});
    assert_eq!(
        render(&cfg, Some(&stale), Some(&state)),
        render(&cfg, Some(&stale), None)
    );
    let out = resolve(
        &cfg,
        &ResolveContext {
            env: Some(&stale),
            state: Some(&state),
            ..Default::default()
        },
    );
    assert_eq!(
        out["small"]["children"][2]["set"],
        json!({"env": "$toggle"})
    );

    // The Widgets Board fills only `env.platform`.
    let board: WidgetConfig = serde_json::from_value(cfg).unwrap();
    let (card, _) = board_card(&board, None, 0, "en", None).unwrap();
    let s = card.card.to_string();
    assert!(s.contains("Fresh") && !s.contains("Updating"), "{s}");
    assert!(s.contains("\"/desktop\""), "{s}");
}
