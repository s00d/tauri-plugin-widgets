//! Store commands: items, configs, data, state, instances, images, secrets, reloads.

use serde::Deserialize;
use tauri::{AppHandle, Runtime, State};

use crate::apply::ApplyOutcome;
use crate::error::Error;
use crate::group::{validate_instance_id, validate_widget_id};
use crate::models::WidgetConfig;
use crate::store::{scoped_id, WidgetInstanceOption};

#[cfg(desktop)]
use crate::desktop::Widget;
#[cfg(mobile)]
use crate::mobile::Widget;

#[tauri::command]
pub async fn set_items<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    key: String,
    value: String,
    group: Option<String>,
) -> Result<bool, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    widget.set_items(&key, &value, &group)
}

#[tauri::command]
pub async fn get_items<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    key: String,
    group: Option<String>,
) -> Result<Option<String>, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    widget.get_items(&key, &group)
}

#[tauri::command]
pub async fn reload_all_timelines<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<bool, Error> {
    widget.reload_all_timelines()
}

#[tauri::command]
pub async fn reload_timelines<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    of_kind: String,
) -> Result<bool, Error> {
    widget.reload_timelines(&of_kind)
}

#[tauri::command]
pub async fn set_widget_config<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    config: serde_json::Value,
    group: Option<String>,
    widget_id: String,
    skip_reload: Option<bool>,
    instance: Option<String>,
) -> Result<ApplyOutcome, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    let id = checked_scoped_id(&widget_id, instance.as_deref())?;
    // Taken as JSON so the fields the typed config drops can be reported (`ignored`).
    let typed = WidgetConfig::deserialize(&config)
        .map_err(|e| Error::new(format!("invalid widget config: {e}")))?;
    crate::write::set_widget_config(
        &widget,
        crate::write::ConfigWrite {
            group: &group,
            scoped_id: &id,
            config: &typed,
            sent: Some(&config),
            skip_reload: skip_reload.unwrap_or(false),
        },
    )
}

/// `widgetId` or `widgetId#instance`, both validated.
fn checked_scoped_id(widget_id: &str, instance: Option<&str>) -> Result<String, Error> {
    validate_widget_id(widget_id)?;
    Ok(scoped_id(widget_id, validate_instance_id(instance)?))
}

/// The one error of a config file that cannot be used, whatever the reason (missing, not a
/// regular file, too big, outside the allowed dirs, not a config): it tells neither whether
/// the path exists, nor its size, nor a line of its content.
pub(crate) const CONFIG_FILE_ERROR: &str =
    "set_widget_config_from_path: no readable widget config at this path";

/// Read and deserialize a [`WidgetConfig`] JSON file from disk. Every failure is
/// [`CONFIG_FILE_ERROR`].
pub(crate) fn load_widget_config_from_path(path: &str) -> Result<WidgetConfig, Error> {
    let fail = || Error::Io(CONFIG_FILE_ERROR.into());
    let path = path.trim();
    if path.is_empty() {
        return Err(fail());
    }
    // Regular files only, bounded: `/dev/zero` or a FIFO would otherwise exhaust memory
    // or block forever.
    const MAX_BYTES: u64 = 4 * 1024 * 1024;
    let meta = std::fs::metadata(path).map_err(|_| fail())?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(fail());
    }
    let raw = std::fs::read_to_string(path).map_err(|_| fail())?;
    serde_json::from_str(&raw).map_err(|_| fail())
}

/// `path` resolved (symlinks and `..` followed) when it lies under the app's resource dir
/// or its app data / local data dir; else [`CONFIG_FILE_ERROR`]. What JavaScript may name
/// for `set_widget_config_from_path`.
fn allowed_config_path<R: Runtime>(
    app: &AppHandle<R>,
    path: &str,
) -> Result<std::path::PathBuf, Error> {
    use tauri::Manager;
    let fail = || Error::Io(CONFIG_FILE_ERROR.into());
    let real = std::fs::canonicalize(path.trim()).map_err(|_| fail())?;
    let p = app.path();
    let inside = [p.resource_dir(), p.app_data_dir(), p.app_local_data_dir()]
        .into_iter()
        .flatten()
        .filter_map(|r| std::fs::canonicalize(r).ok())
        .any(|r| real.starts_with(r));
    if inside {
        Ok(real)
    } else {
        Err(fail())
    }
}

/// Load a [`WidgetConfig`] JSON file, then apply it like [`set_widget_config`].
///
/// `path` must lie under the app's resource dir or its app data / local data dir (after
/// following symlinks). Not in `widgets:default`: grant
/// `widgets:allow-set-widget-config-from-path`. Every refusal is the same error.
#[tauri::command]
pub async fn set_widget_config_from_path<R: Runtime>(
    app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    path: String,
    group: Option<String>,
    widget_id: String,
    skip_reload: Option<bool>,
    instance: Option<String>,
) -> Result<ApplyOutcome, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    let id = checked_scoped_id(&widget_id, instance.as_deref())?;
    let path = allowed_config_path(&app, &path)?;
    widget.set_widget_config_from_path(&path, &group, &id, skip_reload.unwrap_or(false))
}

#[tauri::command]
pub async fn get_widget_config<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
    widget_id: String,
    instance: Option<String>,
) -> Result<Option<WidgetConfig>, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    let id = checked_scoped_id(&widget_id, instance.as_deref())?;
    widget.get_widget_config(&group, &id)
}

/// Values for `{{data.…}}` without resending the layout. `null` clears them.
#[tauri::command]
pub async fn set_widget_data<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    widget_id: String,
    data: serde_json::Value,
    instance: Option<String>,
    group: Option<String>,
    skip_reload: Option<bool>,
) -> Result<bool, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    crate::write::set_widget_data(
        &widget,
        &group,
        &widget_id,
        instance.as_deref(),
        &data,
        skip_reload.unwrap_or(false),
        true,
    )?;
    Ok(true)
}

/// JSON object stored under `key`; empty when missing, empty or not a JSON object.
#[cfg(desktop)]
fn json_layer(
    map: &crate::store::DataMap,
    key: &str,
) -> serde_json::Map<String, serde_json::Value> {
    crate::store::read_value(map, key)
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| match v {
            serde_json::Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default()
}

/// The config's `state` defaults (the placement's own config first, then the widget's), else
/// those of the control whose state widget this is (`control.<id>` / `stateOf`, ADR 0010).
fn state_defaults<R: Runtime>(
    app: &AppHandle<R>,
    widget: &Widget<R>,
    group: &str,
    widget_id: &str,
    instance: Option<&str>,
) -> Result<Option<serde_json::Value>, Error> {
    let own = match instance {
        Some(_) => widget.get_widget_config(group, &scoped_id(widget_id, instance))?,
        None => None,
    };
    let cfg = match own {
        Some(c) => Some(c),
        None => widget.get_widget_config(group, widget_id)?,
    };
    if let Some(state) = cfg.and_then(|c| c.state) {
        return Ok(Some(serde_json::Value::Object(state)));
    }
    match tauri::Manager::try_state::<crate::surfaces::Surfaces>(app) {
        Some(s) => crate::surfaces::control_state_defaults(widget, s.inner(), group, widget_id),
        None => Ok(None),
    }
}

/// Defaults, then `state:{widgetId}`, then `state:{widgetId}#{instance}` of `map`.
#[cfg(desktop)]
fn stored_state(
    map: &crate::store::DataMap,
    widget_id: &str,
    instance: Option<&str>,
    defaults: Option<&serde_json::Value>,
) -> serde_json::Map<String, serde_json::Value> {
    use crate::store::state_key;
    let shared = serde_json::Value::Object(json_layer(map, &state_key(widget_id, None)));
    let own = instance
        .map(|_| serde_json::Value::Object(json_layer(map, &state_key(widget_id, instance))));
    crate::store::merged_state(&[defaults, Some(&shared), own.as_ref()])
}

/// Change a placement's local state (`{{state.…}}`) like a `set` tap does: operators
/// `$toggle` / `$inc` / `$dec`, `null` removes a key, `patch: null` clears the stored
/// state. Returns the merged state (defaults included) and emits `widget-state-changed`.
///
/// `tap: {action?, payload?, refresh?}` (desktop widget window): the call is a widget tap. Its
/// `{{state.…}}` placeholders (`patch` values, `action`, `payload`) are filled from the
/// state right before it, inside the same locked read-modify-write
/// ([`crate::resolve::fill_tap`]), and the filled action is queued in that write like a
/// native tap: it goes out as `widget-action` once a page listens (at once if one does). A
/// tap reading the state behind an action not taken yet waits as `$tap`
/// ([`crate::store::waits_behind_action`]). An empty `patch` writes nothing and does not redraw.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn set_widget_state<R: Runtime>(
    app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    widget_id: String,
    patch: serde_json::Value,
    instance: Option<String>,
    group: Option<String>,
    skip_reload: Option<bool>,
    tap: Option<serde_json::Value>,
) -> Result<serde_json::Value, Error> {
    let (state, _) = write_state(
        &app,
        &widget,
        widget_id,
        patch,
        instance,
        group,
        skip_reload,
        tap,
        true,
    )?;
    Ok(state)
}

/// Apply a `$tap` envelope's tap (`{set, action, payload, instance}` as drawn) now: a tap
/// that waited in the queue behind an action the app had not taken
/// (`tests/fixtures/tap-queue/queue-behind-action.json`). Its `{{state.…}}` is filled
/// from the state now, `set` is written, and the filled action is returned (not emitted):
/// `onWidgetAction` runs it before the next envelope. Returns `{state, action, payload}`.
#[tauri::command]
pub async fn apply_widget_tap<R: Runtime>(
    app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    widget_id: String,
    tap: serde_json::Value,
    group: Option<String>,
) -> Result<serde_json::Value, Error> {
    let instance = tap
        .get("instance")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let set =
        Some(tap.get("set").cloned().unwrap_or_default()).filter(serde_json::Value::is_object);
    let fields = serde_json::json!({"action": tap.get("action"), "payload": tap.get("payload")});
    // Desktop fills inside the locked write; mobile's native write takes a filled patch.
    // ponytail: mobile reads, fills, then writes: an extension tap landing in between is
    // overwritten by the filled values (`$inc` / `$toggle` still apply natively).
    #[cfg(mobile)]
    let (set, fields) = {
        let current = get_widget_state(
            app.clone(),
            widget.clone(),
            widget_id.clone(),
            instance.clone(),
            group.clone(),
        )
        .await?;
        let f = crate::resolve::fill_tap(
            &serde_json::json!({"set": set, "action": fields["action"], "payload": fields["payload"]}),
            Some(&current),
        );
        (
            Some(f["set"].clone()).filter(serde_json::Value::is_object),
            serde_json::json!({"action": f["action"], "payload": f["payload"]}),
        )
    };
    let patch = set.unwrap_or_else(|| serde_json::json!({}));
    let (state, filled) = write_state(
        &app,
        &widget,
        widget_id,
        patch,
        instance,
        group,
        None,
        Some(fields),
        false,
    )?;
    let filled = filled.unwrap_or_default();
    Ok(
        serde_json::json!({"state": state, "action": filled.get("action"), "payload": filled.get("payload")}),
    )
}

/// `set_widget_state`; `emit_action: false` returns the tap's filled fields instead of
/// sending its action.
#[allow(clippy::too_many_arguments)]
fn write_state<R: Runtime>(
    app: &AppHandle<R>,
    widget: &Widget<R>,
    widget_id: String,
    patch: serde_json::Value,
    instance: Option<String>,
    group: Option<String>,
    skip_reload: Option<bool>,
    tap: Option<serde_json::Value>,
    emit_action: bool,
) -> Result<(serde_json::Value, Option<serde_json::Value>), Error> {
    let group = widget.resolve_group(group.as_deref())?;
    validate_widget_id(&widget_id)?;
    let instance = validate_instance_id(instance.as_deref())?;
    if !(patch.is_null() || patch.is_object()) {
        return Err(Error::new("widget state patch must be an object or null"));
    }
    if serde_json::to_vec(&patch)?.len() > crate::resolve::MAX_SOURCE_BYTES {
        return Err(Error::new("widget state patch is too large"));
    }
    if tap.is_some() && !patch.is_object() {
        return Err(Error::new("a tap's patch must be an object"));
    }
    let defaults = state_defaults(app, widget, &group, &widget_id, instance)?;
    // The tap's fields as filled at the tap (desktop).
    #[cfg_attr(mobile, allow(unused_mut))]
    let mut filled: Option<serde_json::Value> = None;
    // Desktop: the tap waits as `$tap` (nothing written) / its action was queued.
    #[cfg_attr(mobile, allow(unused_mut))]
    let (mut waited, mut queued) = (false, false);
    // One read-modify-write under the store lock: an extension's `$inc` between the read
    // and the write is never lost (ADR 0011 I1). A window tap's action is queued in the
    // same write, like a native tap: it waits there for a page that listens
    // (`store::ListenerGate`) instead of going out as `widget-action` to nobody.
    #[cfg(desktop)]
    let state = {
        use crate::store::{
            encode_pending_actions, parse_pending_actions, StoredValue, WidgetActionEnvelope,
            PENDING_ACTIONS_KEY,
        };
        let key = crate::store::state_key(&widget_id, instance);
        let mut out = Err(Error::new("widget state was not written"));
        widget.update_items(&group, |map| {
            let mut queue = parse_pending_actions(
                crate::store::read_value(map, PENDING_ACTIONS_KEY).as_deref(),
            );
            let raw = match patch.as_object() {
                None => String::new(),
                Some(p) => {
                    let current = stored_state(map, &widget_id, instance, defaults.as_ref());
                    let p = match &tap {
                        Some(t) => {
                            let drawn = serde_json::json!({
                                "set": (!p.is_empty()).then_some(p),
                                "action": t.get("action"),
                                "payload": t.get("payload"),
                            });
                            if emit_action
                                && crate::store::waits_behind_action(&queue, &widget_id, &drawn)
                            {
                                // ponytail: `refresh` is not carried; `apply_widget_tap` has none.
                                let mut drawn = drawn;
                                drawn["instance"] = instance.into();
                                let mut env = WidgetActionEnvelope::new(
                                    crate::board::TAP_ACTION,
                                    Some(drawn.to_string()),
                                    widget_id.as_str(),
                                    group.as_str(),
                                );
                                env.instance = instance.map(String::from);
                                queue.push(env);
                                waited = true;
                                out = Ok(current);
                                return match encode_pending_actions(&queue)
                                    .and_then(|q| StoredValue::encode(&q))
                                {
                                    Ok(q) => vec![(PENDING_ACTIONS_KEY.to_string(), Some(q))],
                                    Err(e) => {
                                        out = Err(e);
                                        Vec::new()
                                    }
                                };
                            }
                            let f = crate::resolve::fill_tap(
                                &serde_json::json!({"set": p, "action": t.get("action"), "payload": t.get("payload")}),
                                Some(&serde_json::Value::Object(current.clone())),
                            );
                            let set = f["set"].as_object().cloned().unwrap_or_default();
                            filled = Some(f);
                            set
                        }
                        None => p.clone(),
                    };
                    let mut layer = json_layer(map, &key);
                    crate::store::apply_state_patch(&mut layer, &current, &p);
                    serde_json::Value::Object(layer).to_string()
                }
            };
            if raw.len() > crate::resolve::MAX_SOURCE_BYTES {
                out = Err(Error::new("widget state is too large"));
                return Vec::new();
            }
            let raw = match StoredValue::encode(&raw) {
                Ok(v) => v,
                Err(e) => {
                    out = Err(e);
                    return Vec::new();
                }
            };
            let mut after = map.clone();
            after.insert(key.clone(), raw.clone());
            out = Ok(stored_state(
                &after,
                &widget_id,
                instance,
                defaults.as_ref(),
            ));
            let mut delta = if map.get(&key) == Some(&raw) {
                Vec::new()
            } else {
                vec![(key.clone(), Some(raw))]
            };
            let action = filled
                .as_ref()
                .filter(|_| emit_action)
                .and_then(|f| Some(f).zip(f["action"].as_str()))
                .filter(|(_, a)| !a.is_empty());
            if let Some((f, action)) = action {
                // Like `widget_action` from the window: no instance (actions carry none).
                let payload = match &f["payload"] {
                    serde_json::Value::Null => None,
                    serde_json::Value::String(s) => Some(s.clone()),
                    other => Some(other.to_string()),
                };
                queue.push(WidgetActionEnvelope::new(
                    action,
                    payload,
                    widget_id.as_str(),
                    group.as_str(),
                ));
                match encode_pending_actions(&queue).and_then(|q| StoredValue::encode(&q)) {
                    Ok(q) => {
                        delta.push((PENDING_ACTIONS_KEY.to_string(), Some(q)));
                        queued = true;
                    }
                    Err(e) => {
                        out = Err(e);
                        return Vec::new();
                    }
                }
            }
            delta
        })?;
        out?
    };
    // Native writes the layer (same operators) and returns its merged state; merging the
    // defaults again is harmless if it already did.
    #[cfg(mobile)]
    let state = {
        let native = widget.set_widget_state(&group, &widget_id, instance, &patch)?;
        crate::store::merged_state(&[defaults.as_ref(), native.as_ref()])
    };
    let state = serde_json::Value::Object(state);
    let writes = !waited && (tap.is_none() || patch.as_object().is_some_and(|m| !m.is_empty()));
    if writes {
        emit_state_changed(widget, &group, &widget_id, instance, &state);
        widget.data_changed(&group, &widget_id, instance);
        if !skip_reload.unwrap_or(false) {
            crate::write::reload_after_write(widget);
        }
    }
    // `refresh: true` (a `refresh: "source"` tap): fetch again after the write, before the
    // action (contract v3 order); a throttled or failed refresh still sends the action.
    if !waited
        && tap
            .as_ref()
            .and_then(|t| t.get("refresh"))
            .and_then(serde_json::Value::as_bool)
            == Some(true)
    {
        let _ = widget.refresh_widget_source(&group, &widget_id, instance);
    }
    // Desktop: what was queued goes out now if a page listens, else when one does.
    if waited || queued {
        #[cfg(desktop)]
        widget.poll_once();
        return Ok((state, None));
    }
    // Mobile has no widget window: a tap there is filled natively; send it as given.
    let tap_fields = filled.as_ref().or(tap.as_ref());
    if !emit_action {
        return Ok((state, tap_fields.cloned()));
    }
    if let Some(action) = tap_fields
        .and_then(|t| t.get("action"))
        .and_then(serde_json::Value::as_str)
        .filter(|a| !a.is_empty())
    {
        // Like `widget_action` from the window: no instance (actions carry none).
        widget.send([crate::outbox::Outgoing::new(
            "widget-action",
            serde_json::json!({
                "action": action,
                "payload": tap_fields.and_then(|t| t.get("payload")).cloned().unwrap_or(serde_json::Value::Null),
                "ts": crate::store::now_ms(),
                "widgetId": widget_id,
                "group": group,
            }),
        )]);
    }
    Ok((state, None))
}

/// `widget-state-changed` `{group, widgetId, instance, state}` (open desktop windows redraw).
fn emit_state_changed<R: Runtime>(
    widget: &Widget<R>,
    group: &str,
    widget_id: &str,
    instance: Option<&str>,
    state: &serde_json::Value,
) {
    widget.send([crate::outbox::Outgoing::new(
        "widget-state-changed",
        serde_json::json!({
            "group": group,
            "widgetId": widget_id,
            "instance": instance,
            "state": state,
        }),
    )]);
}

/// A placement's merged local state: config `state` defaults, then the stored state.
#[tauri::command]
pub async fn get_widget_state<R: Runtime>(
    app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    widget_id: String,
    instance: Option<String>,
    group: Option<String>,
) -> Result<serde_json::Value, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    validate_widget_id(&widget_id)?;
    let instance = validate_instance_id(instance.as_deref())?;
    let defaults = state_defaults(&app, &widget, &group, &widget_id, instance)?;
    #[cfg(desktop)]
    let state = {
        let mut map = crate::store::DataMap::new();
        for key in [
            crate::store::state_key(&widget_id, None),
            crate::store::state_key(&widget_id, instance),
        ] {
            if let Some(v) = widget.get_items(&key, &group)? {
                map.insert(key, crate::store::StoredValue::small(&v));
            }
        }
        stored_state(&map, &widget_id, instance, defaults.as_ref())
    };
    #[cfg(mobile)]
    let state = {
        let native = widget.get_widget_state(&group, &widget_id, instance)?;
        crate::store::merged_state(&[defaults.as_ref(), native.as_ref()])
    };
    Ok(serde_json::Value::Object(state))
}

/// Choices for the per-placement picker (Apple Edit Widget sheet; listed for Android
/// and desktop so the app can label placements).
#[tauri::command]
pub async fn set_widget_instances<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    widget_id: String,
    instances: Vec<WidgetInstanceOption>,
    group: Option<String>,
) -> Result<bool, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    crate::write::set_widget_instances(&widget, &group, &widget_id, &instances)?;
    Ok(true)
}

/// WidgetKit push token (hex) for server-driven widget reloads; `null` where none exists.
#[tauri::command]
pub async fn get_widget_push_token<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
) -> Result<Option<String>, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    #[cfg(mobile)]
    {
        widget.widget_push_token(&group)
    }
    #[cfg(desktop)]
    {
        let _ = (widget, group);
        Ok(None)
    }
}

/// Image store (ADR 0008 §3): store each image under its key; per item its size or error.
/// An invalid key rejects the whole call. Widgets reload when something was stored, unless
/// `skip_reload`.
#[tauri::command]
pub async fn preload_images<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    images: Vec<crate::images::ImageItem>,
    group: Option<String>,
    skip_reload: Option<bool>,
) -> Result<Vec<crate::images::Preloaded>, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    let res = widget.preload_images(&group, &images)?;
    if res.iter().any(|r| r.bytes.is_some()) {
        widget.images_changed(&group, skip_reload.unwrap_or(false))?;
    }
    Ok(res)
}

/// Delete stored images (`keys` omitted: all); how many files went. Widgets reload when
/// something went, unless `skip_reload`.
#[tauri::command]
pub async fn clear_images<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    keys: Option<Vec<String>>,
    group: Option<String>,
    skip_reload: Option<bool>,
) -> Result<usize, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    let n = widget.clear_images(&group, keys.as_deref())?;
    if n > 0 {
        widget.images_changed(&group, skip_reload.unwrap_or(false))?;
    }
    Ok(n)
}

/// Store a secret for `{{secret.<name>}}` in `source` headers (ADR 0008 §4). Write-only:
/// nothing returns it. Errors name the kind, never the value.
#[tauri::command]
pub async fn set_widget_secret<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    name: String,
    value: String,
    group: Option<String>,
) -> Result<(), Error> {
    let group = widget.resolve_group(group.as_deref())?;
    crate::secrets::validate_name(&name)?;
    crate::secrets::validate_value(&value)?;
    widget.set_widget_secret(&group, &name, &value)
}

/// Delete a secret; `true` when one was stored.
#[tauri::command]
pub async fn delete_widget_secret<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    name: String,
    group: Option<String>,
) -> Result<bool, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    crate::secrets::validate_name(&name)?;
    widget.delete_widget_secret(&group, &name)
}
