//! Windows Widgets Board over one store map: the card of a Board key (`widgetId` or
//! `widgetId#instance`) and a `set` tap on it. The one core of both writers: the host while
//! the app runs ([`crate::desktop`] `board.rs`), and the provider's helper process with the
//! app closed (`--tauri-widgets-board`, `windows/board_helper.rs`). Pure: a map in, a
//! [`Delta`] out; the caller holds the store lock around read → compute → write.

use serde_json::{Map, Value};

use crate::adaptive_card::{ac_data_key, ac_group_key, ac_template_key};
use crate::images::ImageStore;
use crate::models::WidgetConfig;
use crate::store::{
    self, apply_delta, encode_pending_actions, lookup_keys, parse_pending_actions, read_value,
    state_key, DataMap, Delta, StoredValue, WidgetActionEnvelope, INSTANCE_SEPARATOR,
    PENDING_ACTIONS_KEY,
};

/// Verb of a Board tap that only writes `set` (no `action`): never sent to the app.
pub const SET_VERB: &str = "$set";

/// Action of a tap queued behind an action the app has not taken: its `payload` holds the
/// raw `{set, action, payload, instance}`; the app applies it in queue order (`apply_widget_tap`).
pub const TAP_ACTION: &str = "$tap";

/// `ac:next:{key}`: wall ms when the card must be drawn again (next timeline entry, or the
/// next [`crate::adaptive_card::BOARD_TICK_MS`] while a timer runs). The provider draws it
/// then with the app closed; missing when nothing changes by itself.
pub fn ac_next_key(key: &str) -> String {
    format!("ac:next:{key}")
}

/// Where the provider finds the helper: `{"exe": path, "images": dir}`, written by the host
/// at start (the app exe is the helper, `--tauri-widgets-board`).
pub const HOST_KEY: &str = "board_host";

/// A tap on a Board card: the card's store key, the Board instance tapped, and the
/// `Action.Execute` fields (`verb`, `data.payload`, `data.tap.set`).
#[derive(Debug, Clone, Default)]
pub struct BoardTap {
    /// Store key of the card (`widgetId` or `widgetId#instance`).
    pub key: String,
    /// Widgets Board instance id (the envelope's `instance`).
    pub instance: String,
    /// The action, or [`SET_VERB`] for a tap with `set` only.
    pub verb: String,
    /// `data.payload` of the action.
    pub payload: Option<Value>,
    /// `data.tap.set` as drawn: `{{state.…}}` still unfilled.
    pub set: Map<String, Value>,
}

fn split(key: &str) -> (&str, Option<&str>) {
    match key.split_once(INSTANCE_SEPARATOR) {
        Some((id, inst)) => (id, Some(inst)),
        None => (key, None),
    }
}

fn json_at(map: &DataMap, key: &str) -> Option<Value> {
    read_value(map, key).and_then(|s| serde_json::from_str(&s).ok())
}

fn object_at(map: &DataMap, key: &str) -> Value {
    Value::Object(
        json_at(map, key)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default(),
    )
}

/// The placement's state: config defaults < `state:{id}` < `state:{id}#{instance}`.
fn placement_state(map: &DataMap, config: &WidgetConfig, key: &str) -> Map<String, Value> {
    let (id, instance) = split(key);
    let defaults = config.state.clone().map(Value::Object);
    let shared = object_at(map, &state_key(id, None));
    let own = instance.map(|_| object_at(map, &state_key(id, instance)));
    store::merged_state(&[defaults.as_ref(), Some(&shared), own.as_ref()])
}

/// The config the card of `key` is drawn from: `config:{key}`, for a placement
/// (`id#instance`) without its own the widget's `config:{id}`.
pub fn stored_config(map: &DataMap, key: &str) -> Option<WidgetConfig> {
    let (id, instance) = split(key);
    lookup_keys(store::CONFIG_KEY_PREFIX, id, instance)
        .into_iter()
        .find_map(|k| serde_json::from_str(&read_value(map, &k)?).ok())
}

/// The card of `key` at `now` from its stored config: see [`card_for`].
pub fn card(
    map: &DataMap,
    key: &str,
    now: u64,
    locale: &str,
    images: Option<&ImageStore>,
) -> Option<Delta> {
    let config = stored_config(map, key)?;
    let group = read_value(map, &ac_group_key(key))
        .map(|g| g.into_owned())
        .unwrap_or_else(|| "default".into());
    card_for(map, key, &config, &group, now, locale, images)
}

/// The card of `key` at `now`: entry of now, `{{data.…}}` (`setWidgetData` over the last
/// `source` response), the placement's stored state, store images inlined. Writes the
/// template, its group and `ac:next:` (removed when nothing changes by itself); `None` when
/// the config has no layout.
pub fn card_for(
    map: &DataMap,
    key: &str,
    config: &WidgetConfig,
    group: &str,
    now: u64,
    locale: &str,
    images: Option<&ImageStore>,
) -> Option<Delta> {
    let (id, instance) = split(key);
    let layer = |prefix: &str| {
        lookup_keys(prefix, id, instance)
            .into_iter()
            .find_map(|k| json_at(map, &k))
    };
    let host = layer(store::DATA_KEY_PREFIX);
    let fetched = layer(store::FETCHED_KEY_PREFIX);
    let data = crate::resolve::merge_data([host.as_ref(), fetched.as_ref()]);
    let state = Value::Object(placement_state(map, config, key));
    let mut config = config.clone();
    if let Some(images) = images {
        crate::images::inline_store_images(&mut config, images);
    }
    let (result, next) = crate::adaptive_card::board_card_with_state(
        &config,
        data.as_ref(),
        Some(&state),
        now,
        locale,
        instance,
    )?;
    let template = serde_json::to_string(&result.card).ok()?;
    Some(vec![
        (
            ac_template_key(key),
            Some(StoredValue::encode(&template).ok()?),
        ),
        (ac_data_key(key), Some(StoredValue::small("{}"))),
        (ac_group_key(key), Some(StoredValue::small(group))),
        (
            ac_next_key(key),
            next.map(|n| StoredValue::small(&n.to_string())),
        ),
    ])
}

/// A Board `set` tap at `now`, as a widget window tap does it (`set_widget_state` with
/// `tap`): `{{state.…}}` in `set` / `action` / `payload` filled from the placement's state
/// right before the tap, the patch applied with the same operators, the card redrawn from
/// the new state; `$state` queued, then the action (unless [`SET_VERB`]) with the Board
/// instance. A tap reading the state while the queue holds an untaken action of the widget
/// is only queued as [`TAP_ACTION`]. `None` when `key` has no stored config.
///
/// State, `$state`, `$tap` and the card are the placement's (`{id}#{instance}`, config
/// falling back to `key`'s), as on Android: the action carries that instance and the app
/// answers into it (`setWidgetState(id, patch, { instance })`). Widget-wide taps diverged
/// from that answer (the calculator's queued keys read a stale entry).
pub fn tap(
    map: &DataMap,
    t: &BoardTap,
    now: u64,
    locale: &str,
    images: Option<&ImageStore>,
) -> Option<Delta> {
    let config = stored_config(map, &t.key)?;
    let placement = match split(&t.key) {
        (id, None) => store::scoped_id(id, Some(&t.instance)),
        _ => t.key.clone(),
    };
    let (id, instance) = split(&placement);
    let group = read_value(map, &ac_group_key(&t.key))
        .map(|g| g.into_owned())
        .unwrap_or_else(|| "default".into());
    let current = placement_state(map, &config, &placement);
    let envelope = |action: &str, payload: Option<String>, inst: Option<&str>| {
        let mut e = WidgetActionEnvelope::new(action, payload, id, group.as_str());
        e.ts = now;
        e.instance = inst.map(String::from);
        e
    };
    let mut queue = parse_pending_actions(read_value(map, PENDING_ACTIONS_KEY).as_deref());
    // Behind an action the app has not taken (`tests/fixtures/tap-queue/queue-behind-action.json`):
    // a tap reading the state waits as `$tap`; the app applies it after that action.
    let drawn = serde_json::json!({
        "set": (!t.set.is_empty()).then_some(&t.set),
        "action": (!t.verb.is_empty() && t.verb != SET_VERB).then_some(&t.verb),
        "payload": t.payload,
    });
    if store::waits_behind_action(&queue, id, &drawn) {
        let mut drawn = drawn;
        drawn["instance"] = instance.into();
        queue.push(envelope(
            TAP_ACTION,
            Some(drawn.to_string()),
            Some(&t.instance),
        ));
        return Some(vec![(
            PENDING_ACTIONS_KEY.into(),
            Some(StoredValue::encode(&encode_pending_actions(&queue).ok()?).ok()?),
        )]);
    }
    let filled = crate::resolve::fill_tap(
        &serde_json::json!({"set": t.set, "action": t.verb, "payload": t.payload}),
        Some(&Value::Object(current.clone())),
    );
    let set = filled["set"].as_object().cloned().unwrap_or_default();
    let skey = state_key(id, instance);
    let mut layer = object_at(map, &skey)
        .as_object()
        .cloned()
        .unwrap_or_default();
    store::apply_state_patch(&mut layer, &current, &set);

    let mut delta: Delta = vec![(
        skey,
        Some(StoredValue::encode(&Value::Object(layer).to_string()).ok()?),
    )];
    let mut after = map.clone();
    apply_delta(&mut after, &delta);
    let state = placement_state(&after, &config, &placement);

    let changed = serde_json::json!({"widgetId": id, "instance": instance, "state": state});
    queue.push(envelope(
        store::STATE_ACTION,
        Some(changed.to_string()),
        instance,
    ));
    let action = filled["action"].as_str().unwrap_or_default();
    if !action.is_empty() && action != SET_VERB {
        let payload = match &filled["payload"] {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            other => Some(other.to_string()),
        };
        queue.push(envelope(action, payload, Some(&t.instance)));
    }
    delta.push((
        PENDING_ACTIONS_KEY.into(),
        Some(StoredValue::encode(&encode_pending_actions(&queue).ok()?).ok()?),
    ));
    apply_delta(&mut after, &delta[1..].to_vec());
    if let Some(card) = card_for(&after, &placement, &config, &group, now, locale, images) {
        delta.extend(card);
    }
    Some(delta)
}
