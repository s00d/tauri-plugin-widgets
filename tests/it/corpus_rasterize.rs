//! Corpus: exact SVG output per element (`tests/snapshots/rasterize/*.svg`); any change to
//! the geometry shows up as a diff. `UPDATE_SNAPSHOTS=1 cargo test --test it
//! corpus_rasterize::` rewrites them after an intended change. PNG steps need `rasterize`.

use serde_json::json;
use tauri_plugin_widgets::models::{ElementStyle, GradientConfig, WidgetElement};
use tauri_plugin_widgets::rasterize::{
    clipped_image_svg, element_to_svg, gradient_to_svg, solid_png_data_uri, zstack_size,
};

fn el(v: serde_json::Value) -> WidgetElement {
    serde_json::from_value(v).unwrap()
}

fn cases() -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let pts = json!([{"label": "a", "value": 3}, {"label": "b", "value": 7, "color": "#00ff00"}, {"label": "c", "value": 5}]);
    for (name, ty) in [
        ("chart-bar", "bar"),
        ("chart-line", "line"),
        ("chart-area", "area"),
        ("chart-pie", "pie"),
    ] {
        let e = el(json!({"type": "chart", "chartType": ty, "chartData": pts, "tint": "accent"}));
        out.push((name, element_to_svg(&e).unwrap()));
    }
    let single = el(
        json!({"type": "chart", "chartType": "line", "chartData": [{"label": "x", "value": 2}]}),
    );
    out.push(("chart-line-single", element_to_svg(&single).unwrap()));
    let zero = el(
        json!({"type": "chart", "chartType": "pie", "chartData": [{"label": "x", "value": 0}, {"label": "y", "value": 0}]}),
    );
    out.push(("chart-pie-zero", element_to_svg(&zero).unwrap()));
    let neg = el(
        json!({"type": "chart", "chartType": "bar", "chartData": [{"label": "x", "value": -2}, {"label": "y", "value": 4}]}),
    );
    out.push(("chart-bar-negative", element_to_svg(&neg).unwrap()));
    let big = el(
        json!({"type": "chart", "chartType": "pie", "chartData": [{"label": "x", "value": 3}, {"label": "y", "value": 1}]}),
    );
    out.push(("chart-pie-big-slice", element_to_svg(&big).unwrap()));
    let half = el(
        json!({"type": "chart", "chartType": "pie", "chartData": [{"label": "x", "value": 1}, {"label": "y", "value": 1}]}),
    );
    out.push(("chart-pie-halves", element_to_svg(&half).unwrap()));
    out.push((
        "chart-empty",
        element_to_svg(&el(
            json!({"type": "chart", "chartType": "bar", "chartData": []}),
        ))
        .unwrap_or_default(),
    ));

    let canvas = el(
        json!({"type": "canvas", "width": 120, "height": 80, "elements": [
            {"draw": "circle", "cx": 20, "cy": 20, "r": 10, "fill": "red", "stroke": "#fff", "strokeWidth": 2},
            {"draw": "line", "x1": 0, "y1": 0, "x2": 50, "y2": 40, "stroke": "#123", "strokeWidth": 3, "lineCap": "round"},
            {"draw": "rect", "x": 5, "y": 6, "width": 30, "height": 20, "fill": {"light": "#eee", "dark": "#111"}, "cornerRadius": 4},
            {"draw": "arc", "cx": 60, "cy": 40, "r": 15, "startAngle": 0, "endAngle": 270, "stroke": "good", "strokeWidth": 4},
            {"draw": "arc", "cx": 60, "cy": 40, "r": 10, "startAngle": 90, "endAngle": 120, "fill": "warning"},
            {"draw": "arc", "cx": 60, "cy": 40, "r": 12, "startAngle": 0, "endAngle": 180, "stroke": "#000"},
            {"draw": "text", "x": 10, "y": 70, "content": "a<b & \"c\"", "fontSize": 9, "color": "label", "anchor": "middle"},
            {"draw": "text", "x": 110, "y": 70, "content": "end", "anchor": "end"},
        {"draw": "path", "d": "M0 0 L10 10 Z", "fill": "none", "stroke": "danger"}
        ]}),
    );
    out.push(("canvas-all", element_to_svg(&canvas).unwrap()));

    for (name, style, value) in [
        ("gauge-circular", "circular", 0.25),
        ("gauge-linear", "linear", 0.6),
        ("gauge-default", "", 1.5),
    ] {
        let mut g = json!({"type": "gauge", "value": value, "min": 0, "max": 1, "label": "L", "currentValueLabel": "25%", "tint": "#ff0000"});
        if !style.is_empty() {
            g["gaugeStyle"] = json!(style);
        }
        out.push((name, element_to_svg(&el(g)).unwrap()));
    }
    for (name, total) in [
        ("progress-circular", 2.0),
        ("progress-circular-zero-total", 0.0),
    ] {
        let p = el(
            json!({"type": "progress", "value": 0.5, "total": total, "barStyle": "circular", "label": "P", "tint": "#0f0"}),
        );
        out.push((name, element_to_svg(&p).unwrap()));
    }
    let ranged = el(json!({"type": "gauge", "value": 30, "min": 20, "max": 40}));
    out.push(("gauge-range", element_to_svg(&ranged).unwrap()));

    for (name, shape) in [
        ("shape-circle", "circle"),
        ("shape-capsule", "capsule"),
        ("shape-rect", "rectangle"),
    ] {
        let e = el(
            json!({"type": "shape", "shapeType": shape, "fill": "#abcdef", "stroke": "#000", "strokeWidth": 2, "size": 40,
            "frame": {"width": 60, "height": 30}, "cornerRadius": 6}),
        );
        out.push((name, element_to_svg(&e).unwrap()));
    }

    for (name, ty, dir) in [
        ("gradient-linear-ttb", "linear", "topToBottom"),
        ("gradient-linear-btt", "linear", "bottomToTop"),
        ("gradient-linear-ltr", "linear", "leadingToTrailing"),
        ("gradient-linear-rtl", "linear", "trailingToLeading"),
        (
            "gradient-linear-diag",
            "linear",
            "topLeadingToBottomTrailing",
        ),
        (
            "gradient-linear-diag2",
            "linear",
            "topTrailingToBottomLeading",
        ),
        ("gradient-radial", "radial", "topToBottom"),
        ("gradient-angular", "angular", "topToBottom"),
    ] {
        let g: GradientConfig = serde_json::from_value(json!({"gradientType": ty, "colors": ["#ff0000", "#00ff00", "#0000ff"], "direction": dir})).unwrap();
        out.push((name, gradient_to_svg(&g, 100.0, 50.0)));
    }

    let z = el(
        json!({"type": "zstack", "frame": {"width": 80, "height": 80}, "background": "#222", "cornerRadius": 8, "children": [
            {"type": "shape", "shapeType": "circle", "fill": "#f00", "size": 40},
            {"type": "gauge", "value": 0.5, "gaugeStyle": "circular"},
            {"type": "text", "content": "ignored"}
        ]}),
    );
    out.push(("zstack", element_to_svg(&z).unwrap_or_default()));
    let zs = el(json!({"type": "zstack", "children": [
        {"type": "shape", "shapeType": "circle", "fill": "#f00", "size": 40},
        {"type": "gauge", "value": 0.5}
    ]}));
    out.push((
        "zstack-svg-only",
        element_to_svg(&zs).unwrap_or_else(|| "none".into()),
    ));
    let zt = el(
        json!({"type": "zstack", "children": [{"type": "text", "content": "T", "fontSize": 12}]}),
    );
    out.push((
        "zstack-text",
        element_to_svg(&zt).unwrap_or_else(|| "none".into()),
    ));
    let zi = el(
        json!({"type": "zstack", "children": [{"type": "image", "systemName": "star.fill", "size": 20}]}),
    );
    out.push((
        "zstack-image",
        element_to_svg(&zi).unwrap_or_else(|| "none".into()),
    ));
    let zti = el(
        json!({"type": "zstack", "children": [{"type": "text", "content": "A"}, {"type": "image", "systemName": "star"}, {"type": "text", "content": "B"}]}),
    );
    out.push((
        "zstack-text-image",
        element_to_svg(&zti).unwrap_or_else(|| "none".into()),
    ));

    // v2: series, axes, legend, scale bounds, curves, donut, point.
    let two = json!([
        {"label": "M", "value": 2, "series": "A"}, {"label": "T", "value": 6, "series": "A"},
        {"label": "W", "value": 4, "series": "A"}, {"label": "M", "value": 5, "series": "B", "color": "#f472b6"},
        {"label": "T", "value": 3, "series": "B", "color": "#f472b6"}, {"label": "W", "value": 12, "series": "B", "color": "#f472b6"}
    ]);
    for (name, extra) in [
        (
            "chart-series-line-legend",
            json!({"chartType": "line", "showLegend": true, "showYAxis": true, "yMin": 0, "yMax": 10, "interpolation": "monotone"}),
        ),
        (
            "chart-area-step",
            json!({"chartType": "area", "interpolation": "step", "showXAxis": true}),
        ),
        (
            "chart-bar-grouped",
            json!({"chartType": "bar", "showLegend": true, "yMax": 10, "showYAxis": true}),
        ),
        (
            "chart-point-series",
            json!({"chartType": "point", "showXAxis": false, "tint": "#22c55e"}),
        ),
    ] {
        let mut c = json!({"type": "chart", "chartData": two});
        c.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        out.push((name, element_to_svg(&el(c)).unwrap()));
    }
    out.push((
        "chart-donut-legend",
        element_to_svg(&el(json!({"type": "chart", "chartType": "pie", "innerRadius": 0.6, "showLegend": true,
            "chartData": [{"label": "a", "value": 3, "color": "#0ea5e9"}, {"label": "b", "value": 2}, {"label": "c", "value": 1}]})))
        .unwrap(),
    ));
    out.push((
        "chart-line-aspect",
        element_to_svg(&el(
            json!({"type": "chart", "chartType": "line", "aspectRatio": 2, "chartData": pts, "showXAxis": false, "showLegend": true}),
        ))
        .unwrap(),
    ));
    let stops: GradientConfig = serde_json::from_value(json!({"gradientType": "linear",
        "stops": [{"color": "#0f172a", "location": 0}, {"color": "#1e3a8a", "location": 0.7}, {"color": "#7c3aed", "location": 1}],
        "startPoint": {"x": 0, "y": 0}, "endPoint": {"x": 1, "y": 0.5}})).unwrap();
    out.push((
        "gradient-stops-points",
        gradient_to_svg(&stops, 100.0, 50.0),
    ));
    let radial: GradientConfig = serde_json::from_value(json!({"gradientType": "radial",
        "stops": [{"color": "#fff", "location": 0.2}, {"color": "#000", "location": 1}],
        "startPoint": {"x": 0.25, "y": 0.75}}))
    .unwrap();
    out.push((
        "gradient-radial-center",
        gradient_to_svg(&radial, 100.0, 50.0),
    ));
    let start_only: GradientConfig = serde_json::from_value(
        json!({"gradientType": "angular", "colors": ["#f00", "#00f"], "startPoint": {"x": 1, "y": 0}}),
    )
    .unwrap();
    out.push((
        "gradient-angular-start",
        gradient_to_svg(&start_only, 100.0, 50.0),
    ));
    for (name, shape) in [
        (
            "shape-rounded-rect",
            json!({"type": "shape", "shapeType": "roundedRectangle", "fill": "#22c55e", "cornerRadius": 10, "size": 44}),
        ),
        (
            "shape-rounded-aspect",
            json!({"type": "shape", "shapeType": "roundedRectangle", "fill": "#22c55e", "cornerRadius": 4, "aspectRatio": 2, "frame": {"minHeight": 20}}),
        ),
        (
            "shape-ellipse",
            json!({"type": "shape", "shapeType": "ellipse", "fill": "#f59e0b", "size": 44}),
        ),
        (
            "shape-ellipse-frame",
            json!({"type": "shape", "shapeType": "ellipse", "fill": "#f59e0b", "aspectRatio": 2, "frame": {"width": 60}}),
        ),
    ] {
        out.push((name, element_to_svg(&el(shape)).unwrap()));
    }
    for (name, p) in [
        (
            "progress-bar-track",
            json!({"type": "progress", "value": 0.3, "tint": "#22c55e", "trackColor": "#374151", "thickness": 8}),
        ),
        (
            "progress-bar-empty",
            json!({"type": "progress", "value": 0, "total": 0, "trackColor": "#374151"}),
        ),
        (
            "progress-circular-track",
            json!({"type": "progress", "value": 0.5, "barStyle": "circular", "trackColor": "#374151", "thickness": 8, "label": "P"}),
        ),
        (
            "gauge-linear-ends",
            json!({"type": "gauge", "value": 0.4, "gaugeStyle": "linear", "minLabel": "0", "maxLabel": "100", "tint": "#f59e0b"}),
        ),
        (
            "gauge-circular-ends",
            json!({"type": "gauge", "value": 0.4, "minLabel": "lo", "maxLabel": "hi", "label": "L", "currentValueLabel": "40"}),
        ),
    ] {
        out.push((name, element_to_svg(&el(p)).unwrap()));
    }
    out.push((
        "clip-rounded-image",
        clipped_image_svg("data:image/png;base64,AAAA", 40.0, 40.0, 8.0),
    ));
    out
}

/// Given a circular gauge with a value label and a label on a light card (Widgets Board
/// light theme), Then both labels are drawn in the gauge's tint, never in fixed white.
#[test]
fn gauge_labels_follow_the_tint() {
    let svg = element_to_svg(&el(json!({
        "type": "gauge", "value": 0.4, "gaugeStyle": "circular", "tint": "#336699",
        "currentValueLabel": "40%", "label": "Steps"
    })))
    .unwrap();
    let texts: Vec<&str> = svg.split("<text").skip(1).collect();
    assert_eq!(texts.len(), 2, "{svg}");
    for t in texts {
        assert!(t.contains(r##"fill="#336699""##), "{t}");
    }
}

#[test]
fn svg_snapshots() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/rasterize");
    let update = std::env::var("UPDATE_SNAPSHOTS").is_ok_and(|v| v == "1");
    let mut drift = Vec::new();
    for (name, svg) in cases() {
        let path = dir.join(format!("{name}.svg"));
        if update || !path.exists() {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &svg).unwrap();
            continue;
        }
        if std::fs::read_to_string(&path).unwrap() != svg {
            drift.push(name);
        }
    }
    assert!(
        drift.is_empty(),
        "SVG drift (UPDATE_SNAPSHOTS=1 to accept): {drift:?}"
    );
}

/// Element -> SVG -> PNG: chart bars / shape circle as SVG, then line chart and gradient as
/// PNG data URIs; non-graphic elements and non-SVG input are refused.
#[test]
fn elements_render_to_svg_then_png() {
    let bar = el(json!({"type": "chart", "chartType": "bar",
        "chartData": [{"label": "a", "value": 3}, {"label": "b", "value": 5}]}));
    let svg = element_to_svg(&bar).unwrap();
    assert!(svg.contains("<svg") && svg.contains("<rect"), "{svg}");
    let circle = el(json!({"type": "shape", "shapeType": "circle", "size": 32}));
    assert!(element_to_svg(&circle).unwrap().contains("<circle"));

    #[cfg(feature = "rasterize")]
    {
        use tauri_plugin_widgets::rasterize::{
            element_to_png_data_uri, gradient_to_png_data_uri, svg_to_data_uri,
        };
        let line = el(json!({"type": "chart", "chartType": "line",
            "chartData": [{"label": "a", "value": 1}, {"label": "b", "value": 2}]}));
        let uri = element_to_png_data_uri(&line).unwrap();
        assert!(uri.starts_with("data:image/png;base64,") && uri.len() > 64);
        let g: GradientConfig =
            serde_json::from_value(json!({"gradientType": "linear", "colors": ["#f00", "#00f"]}))
                .unwrap();
        let uri = gradient_to_png_data_uri(&g).unwrap();
        assert!(uri.starts_with("data:image/png;base64,") && uri.len() > 60);
        assert!(element_to_png_data_uri(&el(json!({"type": "text", "content": "x"}))).is_err());
        assert!(svg_to_data_uri("not svg").is_err());
    }
}

/// A colour encoded as a 1x1 PNG reads back as that pixel (decoded by a real PNG decoder
/// with `rasterize`); non-hex input is refused.
#[test]
fn solid_png_round_trips() {
    assert_eq!(solid_png_data_uri("red"), None);
    assert_eq!(solid_png_data_uri("#12345"), None);
    for (hex, rgba) in [
        ("#1a1a2e", [0x1a, 0x1a, 0x2e, 0xff]),
        ("#4caf5040", [0x4c, 0xaf, 0x50, 0x40]),
        ("#fff", [0xff, 0xff, 0xff, 0xff]),
    ] {
        let uri = solid_png_data_uri(hex).unwrap();
        let b64 = uri.strip_prefix("data:image/png;base64,").unwrap();
        #[cfg(feature = "rasterize")]
        {
            use base64::Engine;
            let png = base64::engine::general_purpose::STANDARD
                .decode(b64)
                .unwrap();
            let px = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
            assert_eq!((px.width(), px.height()), (1, 1));
            // tiny-skia stores premultiplied colour.
            let c = px.pixel(0, 0).unwrap().demultiply();
            assert_eq!([c.red(), c.green(), c.blue(), c.alpha()], rgba, "{hex}");
        }
        #[cfg(not(feature = "rasterize"))]
        let _ = (b64, rgba);
    }
}

/// A badge zstack keeps its shape size, a layout zstack fills its slot (None), a frame wins.
#[test]
fn zstack_badge_layout_and_frame() {
    let badge = [
        el(json!({"type": "shape", "shapeType": "rectangle", "size": 20})),
        el(json!({"type": "text", "content": "S"})),
    ];
    let none = ElementStyle::default();
    assert_eq!(zstack_size(&badge, &none), Some((20.0, 20.0)));
    let layout = [el(json!({"type": "vstack", "children": []}))];
    assert_eq!(zstack_size(&layout, &none), None);
    let framed: ElementStyle =
        serde_json::from_value(json!({"frame": {"width": 40, "height": 30}})).unwrap();
    assert_eq!(zstack_size(&layout, &framed), Some((40.0, 30.0)));
}

/// Given SVG markup from the app (`preloadImages({svg})`, Adaptive Card charts),
/// When it is rasterized,
/// Then an `<image>` that points at a local file (absolute path or `file:` URL) draws
/// nothing, while a `data:` image still draws; and a huge declared size is clamped to
/// `MAX_RASTER_SIDE` px per side after the scale, keeping the aspect ratio.
#[cfg(feature = "rasterize")]
#[test]
fn svg_input_reads_no_files_and_is_size_capped() {
    use base64::Engine;
    use tauri_plugin_widgets::rasterize::{svg_to_png, MAX_RASTER_SIDE};

    let red_uri = solid_png_data_uri("#ff0000").unwrap();
    let red_b64 = red_uri.strip_prefix("data:image/png;base64,").unwrap();
    let red = base64::engine::general_purpose::STANDARD
        .decode(red_b64)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("red.png");
    std::fs::write(&file, &red).unwrap();
    let path = file.to_string_lossy().into_owned();

    let center = |href: &str| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image width="10" height="10" xlink:href="{href}"/></svg>"#
        );
        let png = svg_to_png(&svg, 1.0).unwrap();
        let px = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
        let c = px.pixel(5, 5).unwrap().demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    };
    assert_eq!(center(&path), [0, 0, 0, 0], "absolute path was read");
    assert_eq!(
        center(&format!("file://{path}")),
        [0, 0, 0, 0],
        "file: URL was read"
    );
    assert_eq!(center(&red_uri), [255, 0, 0, 255], "data: image");

    let size = |w: u32, h: u32, scale: f32| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><rect width="{w}" height="{h}" fill="red"/></svg>"#
        );
        let png = svg_to_png(&svg, scale).unwrap();
        let px = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
        (px.width(), px.height())
    };
    assert_eq!(MAX_RASTER_SIDE, 4096);
    assert_eq!(size(8000, 10, 1.0), (4096, 6));
    assert_eq!(size(2000, 1000, 3.0), (4096, 2048));
    assert_eq!(
        size(100, 50, 3.0),
        (300, 150),
        "small images keep their scale"
    );
}
