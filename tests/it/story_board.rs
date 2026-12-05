//! Windows Widgets Board with the app closed: the provider's helper process
//! (`--tauri-widgets-board`) runs `board::tap` / `board::card` over the store map, the
//! same core the host's own Board writes use.

use serde_json::{json, Value};
use tauri_plugin_widgets::board::{self, BoardTap, SET_VERB};
use tauri_plugin_widgets::store::{apply_delta, parse_pending_actions, DataMap};

const NOW: u64 = 1_785_000_000_000;

fn store_with(config: Value) -> DataMap {
    let mut map = DataMap::new();
    map.insert("config:fit".into(), config.to_string());
    map.insert("ac:group:fit".into(), "group.demo".into());
    map
}

fn template(map: &DataMap) -> String {
    map.get("ac:template:fit").cloned().unwrap_or_default()
}

fn state(map: &DataMap) -> Value {
    serde_json::from_str(map.get("state:fit").map_or("{}", String::as_str)).unwrap()
}

/// The Board `Action.Execute` whose `data.tap` carries a `set`.
fn set_actions(card: &Value, out: &mut Vec<Value>) {
    match card {
        Value::Object(m) => {
            if m.get("type") == Some(&json!("Action.Execute"))
                && m.get("data").and_then(|d| d.get("tap")).is_some()
            {
                out.push(card.clone());
            }
            m.values().for_each(|v| set_actions(v, out));
        }
        Value::Array(a) => a.iter().for_each(|v| set_actions(v, out)),
        _ => {}
    }
}

fn tap(map: &mut DataMap, action: &Value) {
    let t = BoardTap {
        key: "fit".into(),
        instance: "B1".into(),
        verb: action["verb"].as_str().unwrap_or_default().into(),
        payload: action["data"].get("payload").cloned(),
        set: action["data"]["tap"]["set"]
            .as_object()
            .cloned()
            .unwrap_or_default(),
    };
    let delta = board::tap(map, &t, NOW, "en", None).expect("tap applies");
    apply_delta(map, &delta);
}

/// Given a Board widget whose link adds a glass of water (`set: {n: "$inc"}`) and whose
/// button copies the count (`set: {m: "{{state.n}}"}`, action `copied`), when the user taps
/// them on the Board with the app closed, then the provider writes the state as a widget
/// window tap does (operators against the current state, `{{state.…}}` filled at the tap),
/// redraws the card from it, and queues `$state` and the action for the app.
#[test]
fn a_board_set_tap_without_the_app_writes_state_and_redraws_the_card() {
    let mut map = store_with(json!({
        "state": {"n": 7},
        "medium": {"type": "vstack", "children": [
            {"type": "link", "set": {"n": "$inc"},
             "children": [{"type": "text", "content": "Water {{state.n}}"}]},
            {"type": "button", "label": "Copy", "set": {"m": "{{state.n}}"}, "action": "copied"}
        ]}
    }));
    let delta = board::card(&map, "fit", NOW, "en", None).expect("card");
    apply_delta(&mut map, &delta);
    assert!(template(&map).contains("Water 7"), "{}", template(&map));
    assert_eq!(map["ac:group:fit"], "group.demo");

    // The link has no action and no url: it taps through the provider, raw `set` and all.
    let card: Value = serde_json::from_str(&template(&map)).unwrap();
    let mut actions = Vec::new();
    set_actions(&card, &mut actions);
    assert_eq!(actions.len(), 2, "{card}");
    let (link, button) = (&actions[0], &actions[1]);
    assert_eq!(link["verb"], SET_VERB);
    assert_eq!(link["data"]["tap"]["set"], json!({"n": "$inc"}));
    assert_eq!(button["verb"], "copied");
    assert_eq!(button["data"]["tap"]["set"], json!({"m": "{{state.n}}"}));

    // Two taps on the link before any redraw reached the Board: both count.
    tap(&mut map, link);
    tap(&mut map, link);
    assert_eq!(state(&map), json!({"n": 9}));
    assert!(template(&map).contains("Water 9"), "{}", template(&map));

    // The button's `{{state.n}}` is the state at the tap, not at the last draw.
    tap(&mut map, button);
    assert_eq!(state(&map), json!({"n": 9, "m": "9"}));

    let queued = parse_pending_actions(map.get("pending_actions").map(String::as_str));
    let names: Vec<&str> = queued.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(
        names,
        ["$state", "$state", "$state", "copied"],
        "{queued:?}"
    );
    let last_state: Value = serde_json::from_str(queued[2].payload.as_deref().unwrap()).unwrap();
    assert_eq!(last_state["state"], json!({"n": 9, "m": "9"}));
    assert!(queued
        .iter()
        .all(|e| e.group == "group.demo" && e.widget_id == "fit"));
    assert_eq!(queued[3].instance.as_deref(), Some("B1"));
}

/// Given a Board widget with a timeline entry later on, when the provider draws it with the
/// app closed, then the card shows the entry of now and names when the next one starts
/// (`ac:next:`), and a draw at that time shows the next entry.
#[test]
fn a_board_card_picks_the_entry_by_time_and_names_the_next_change() {
    let mut map = store_with(json!({
        "medium": {"type": "text", "content": "Green"},
        "entries": [{"at": NOW + 30_000, "medium": {"type": "text", "content": "Red"}}]
    }));
    let d = board::card(&map, "fit", NOW, "en", None).unwrap();
    apply_delta(&mut map, &d);
    assert!(template(&map).contains("Green"));
    assert_eq!(map["ac:next:fit"], (NOW + 30_000).to_string());

    let d = board::card(&map, "fit", NOW + 30_000, "en", None).unwrap();
    apply_delta(&mut map, &d);
    assert!(template(&map).contains("Red"), "{}", template(&map));
    assert!(!map.contains_key("ac:next:fit"));
}

/// Given a Board widget with a running countdown, when the provider draws it, then it names
/// the next redraw one Board tick later.
#[test]
fn a_running_timer_names_the_next_board_tick() {
    let mut map = store_with(json!({
        "medium": {"type": "timer", "targetDate": "2030-01-01T00:00:00Z"}
    }));
    let d = board::card(&map, "fit", NOW, "en", None).unwrap();
    apply_delta(&mut map, &d);
    assert_eq!(
        map["ac:next:fit"],
        (NOW + tauri_plugin_widgets::adaptive_card::BOARD_TICK_MS).to_string()
    );
}
