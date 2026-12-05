//! Story: one config rendered for each host size (Adaptive Cards / Widgets Board).

use serde_json::json;
use tauri_plugin_widgets::adaptive_card::{
    board_card, to_adaptive_card_for_size, validate_card_structure,
};
use tauri_plugin_widgets::models::{text, WidgetConfig, WidgetElement};

fn t(s: &str) -> WidgetElement {
    text(s).into()
}

/// Given configs with some of the small / medium / large layouts,
/// When each is transpiled per size, then as one Widgets Board card, then as a board card
/// with data, an instance, strings and a timeline entry,
/// Then a missing size falls back to the nearest one (small <- medium/large, medium <-
/// large), the board card has one `$when` branch per distinct layout (none for one
/// branch), host data overrides config data, and the entry switches in at its time with
/// the next change reported until then. A light / dark background gives one branch per
/// host theme (`$host.hostTheme`, dark when unset), a plain one none.
#[test]
fn size_fallback_then_board_branches_then_board_timeline() {
    // 1. Exact sizes, then fallbacks, none at all.
    let has = |c: &WidgetConfig, size: &str, want: &str| {
        to_adaptive_card_for_size(c, size)
            .unwrap()
            .card
            .to_string()
            .contains(want)
    };
    let mut all = WidgetConfig::small(t("S"));
    all.medium = Some(t("M"));
    all.large = Some(t("L"));
    assert!(has(&all, "large", "\"L\""));
    assert!(has(&all, "medium", "\"M\""));
    assert!(has(&all, "small", "\"S\""));
    let only_small = WidgetConfig::small(t("S"));
    assert!(has(&only_small, "large", "\"S\""));
    assert!(has(&only_small, "medium", "\"S\""));
    let only_large = WidgetConfig {
        large: Some(t("L")),
        ..Default::default()
    };
    assert!(has(&only_large, "medium", "\"L\""));
    assert!(to_adaptive_card_for_size(&WidgetConfig::default(), "small").is_none());

    // 2. Board card: one `$when` body per distinct layout; medium falls back to small.
    let cfg: WidgetConfig = serde_json::from_value(json!({
        "small": {"type": "text", "content": "S"},
        "large": {"type": "text", "content": "L"}
    }))
    .unwrap();
    let (r, _) = board_card(&cfg, None, 0, "en", None).unwrap();
    validate_card_structure(&r.card).unwrap();
    let body = r.card["body"].as_array().unwrap();
    assert_eq!(body.len(), 2, "{}", r.card);
    assert_eq!(
        body[0]["$when"],
        "${$host.widgetSize == \"small\" || $host.widgetSize == \"medium\"}"
    );
    assert!(body[0].to_string().contains("\"S\""));
    assert_eq!(body[1]["$when"], "${$host.widgetSize == \"large\"}");
    assert!(body[1].to_string().contains("\"L\""));
    let one: WidgetConfig =
        serde_json::from_value(json!({"medium": {"type": "text", "content": "M"}})).unwrap();
    let (r, _) = board_card(&one, None, 0, "en", None).unwrap();
    assert!(!r.card.to_string().contains("$when"));

    // 3. Board timeline.
    let cfg: WidgetConfig = serde_json::from_value(json!({
        "data": {"city": "London", "t": 1},
        "medium": {"type": "text", "content": "{{data.city}} {{data.t}} {{instance}}"},
        "entries": [{"at": 100, "medium": {"type": "text", "content": "{{t.later}}"}}],
        "strings": {"en": {"later": "Later"}}
    }))
    .unwrap();
    let host = json!({"t": 21});
    let (now, next) = board_card(&cfg, Some(&host), 50, "en", Some("B1")).unwrap();
    let s = now.card.to_string();
    assert!(s.contains("London 21 B1"), "{s}");
    assert_eq!(next, Some(100));
    let (later, next) = board_card(&cfg, None, 100, "en", None).unwrap();
    assert!(later.card.to_string().contains("Later"));
    assert_eq!(next, None);
    assert!(board_card(&WidgetConfig::default(), None, 0, "en", None).is_none());
    // A running timer / time range moves the card: rebuilt a minute later (the Board has no
    // clock of its own); a finished one does not.
    const NOW: u64 = 978_307_200_000; // 2001-01-01T00:00:00Z
    for (el, next) in [
        (
            json!({"type": "timer", "targetDate": "2001-01-01T01:00:00Z"}),
            Some(NOW + 60_000),
        ),
        (
            json!({"type": "timer", "targetDate": "2000-12-31T00:00:00Z", "counting": "up"}),
            Some(NOW + 60_000),
        ),
        (
            json!({"type": "timer", "targetDate": "2000-12-31T00:00:00Z"}),
            None,
        ),
        (
            json!({"type": "progress", "value": 0, "startAt": NOW - 1, "endAt": NOW + 1}),
            Some(NOW + 60_000),
        ),
        (
            json!({"type": "progress", "value": 0, "startAt": NOW - 2, "endAt": NOW - 1}),
            None,
        ),
    ] {
        let cfg: WidgetConfig = serde_json::from_value(json!({"small": el})).unwrap();
        let (_, got) = board_card(&cfg, None, NOW, "en", None).unwrap();
        assert_eq!(got, next, "{el}");
    }

    // 4. Board theme: an adaptive background is drawn per host theme.
    let bg = |background: serde_json::Value| -> WidgetConfig {
        serde_json::from_value(json!({"small": {"type": "vstack", "background": background,
            "children": [{"type": "text", "content": "x"}]}}))
        .unwrap()
    };
    let (r, _) = board_card(&bg(json!("#123456")), None, 0, "en", None).unwrap();
    assert!(!r.card.to_string().contains("$when"), "{}", r.card);
    let adaptive = bg(json!({"light": "#fafafa", "dark": "#101010"}));
    let (r, _) = board_card(&adaptive, None, 0, "en", None).unwrap();
    validate_card_structure(&r.card).unwrap();
    let body = r.card["body"].as_array().unwrap();
    assert_eq!(body.len(), 2, "{}", r.card);
    assert_eq!(body[0]["$when"], "${$host.hostTheme == \"light\"}");
    assert!(body[0]["id"].as_str().unwrap().contains("card:#fafafa"));
    assert_eq!(body[1]["$when"], "${$host.hostTheme != \"light\"}");
    assert!(body[1]["id"].as_str().unwrap().contains("card:#101010"));
}
