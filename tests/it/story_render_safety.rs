//! Story: widget JSON never breaks the Adaptive Card renderer. Shared inputs
//! (`tests/fixtures/render-safety/extremes.json`, as the Swift / Kotlin / TS ports): zero,
//! inverted and huge spans, negative sizes, bars and charts inside a `link`.

use serde_json::Value;
use tauri_plugin_widgets::adaptive_card::{to_adaptive_card, with_now};
use tauri_plugin_widgets::models::WidgetElement;
use tauri_plugin_widgets::rasterize::element_to_svg;

fn fixture() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/render-safety/extremes.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// Every node of `v` (the element and its `children`), depth first.
fn walk<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    out.push(v);
    for c in v["children"].as_array().into_iter().flatten() {
        walk(c, out);
    }
}

/// Values of every `name="…"` attribute in `svg`.
fn attrs<'a>(svg: &'a str, name: &str) -> Vec<&'a str> {
    let key = format!(" {name}=\"");
    svg.match_indices(&key)
        .map(|(i, _)| {
            let rest = &svg[i + key.len()..];
            &rest[..rest.find('"').unwrap()]
        })
        .collect()
}

/// Given each fixture element, When it is transpiled to a card and each of its
/// progress / gauge / chart / canvas / zstack nodes is drawn to SVG and PNG, Then nothing
/// panics, no number is NaN or infinite, and no size, radius, stroke width or dash length
/// is negative.
#[test]
fn extreme_inputs_draw_finite_non_negative_geometry() {
    let fx = fixture();
    let now = fx["nowMs"].as_u64().unwrap();
    for (i, root) in fx["elements"].as_array().unwrap().iter().enumerate() {
        let el: WidgetElement = serde_json::from_value(root.clone()).unwrap();
        let card = with_now(now, || to_adaptive_card(&el)).card.to_string();
        assert!(
            !card.contains("NaN") && !card.contains("inf"),
            "#{i} card: {card}"
        );
        let mut nodes = Vec::new();
        walk(root, &mut nodes);
        for n in nodes {
            let leaf: WidgetElement = serde_json::from_value(n.clone()).unwrap();
            let Some(svg) = with_now(now, || element_to_svg(&leaf)) else {
                continue;
            };
            assert!(
                !svg.contains("NaN") && !svg.contains("inf"),
                "#{i} {n}: {svg}"
            );
            for a in [
                "width",
                "height",
                "stroke-width",
                "r",
                "rx",
                "stroke-dasharray",
            ] {
                for v in attrs(&svg, a) {
                    for x in v.split(',') {
                        let x: f64 = x.trim().parse().unwrap_or_else(|_| panic!("#{i} {a}={v}"));
                        assert!(x.is_finite() && x >= 0.0, "#{i} {n}: {a}={v} in {svg}");
                    }
                }
            }
            // An oversized picture may be refused (an error), never a panic.
            #[cfg(feature = "rasterize")]
            let _ = tauri_plugin_widgets::rasterize::svg_to_png(&svg, 1.0);
        }
    }
}
