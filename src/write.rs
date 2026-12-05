//! The shared config / data / instances write core of desktop and mobile (ADR 0012 §2).
//!
//! No trait: desktop and mobile are never compiled together. Each calls the *port surface*,
//! inherent methods both `Widget`s define with the same signatures (`write_delta`,
//! `write_config`, `reload`, `config_written`, `data_written`, `trace`, plus the public
//! `get_items` / `remember_group`).

use serde_json::Value;
use tauri::Runtime;

use crate::apply::{config_content_hash, ApplyOutcome, ReloadOutcome, SkipReason};
use crate::error::Error;
use crate::models::WidgetConfig;
use crate::store::{config_key, data_key, instances_key, WidgetInstanceOption};
use crate::trace::TraceEvent;
use crate::Result;

#[cfg(desktop)]
use crate::desktop::{store::Reload, Widget};
#[cfg(mobile)]
use crate::mobile::{store::Reload, Widget};

/// One `setWidgetConfig`: where, what, and the JSON as sent (for [`ApplyOutcome::ignored`]).
pub(crate) struct ConfigWrite<'a> {
    pub group: &'a str,
    pub scoped_id: &'a str,
    pub config: &'a WidgetConfig,
    /// The config as the caller sent it, when it came as JSON (command, file).
    pub sent: Option<&'a Value>,
    pub skip_reload: bool,
}

/// The hash of the config each widget last stored through [`set_widget_config`], owned by
/// the port's `Widget`. An identical config is a no-op on every port without reading the
/// store back: Android keeps Kotlin's preprocessed JSON, which never equals Rust's, so the
/// store comparison alone re-applied every identical config. Any other write of a config
/// key ([`Self::forget_key`], from the ports' item writes) drops the entry.
#[derive(Default)]
pub(crate) struct AppliedConfigs {
    hashes: std::sync::Mutex<std::collections::HashMap<(String, String), u64>>,
    /// Compare → write → record of one config at a time, so two writes in flight cannot
    /// leave the hash of the one the store did not keep.
    // ponytail: one lock for all widgets; per-widget locks if configs write concurrently.
    writing: std::sync::Mutex<()>,
}

impl AppliedConfigs {
    fn is(&self, group: &str, scoped_id: &str, hash: u64) -> bool {
        let hashes = self.hashes.lock().unwrap();
        hashes.get(&(group.to_string(), scoped_id.to_string())) == Some(&hash)
    }

    fn record(&self, group: &str, scoped_id: &str, hash: u64) {
        let mut hashes = self.hashes.lock().unwrap();
        hashes.insert((group.to_string(), scoped_id.to_string()), hash);
    }

    /// `key` of `group` was written by another path (items, a delta): its config is unknown.
    pub(crate) fn forget_key(&self, group: &str, key: &str) {
        if let Some(scoped_id) = key.strip_prefix(crate::store::CONFIG_KEY_PREFIX) {
            let mut hashes = self.hashes.lock().unwrap();
            hashes.remove(&(group.to_string(), scoped_id.to_string()));
        }
    }
}

/// What a port's config write stored (port surface `write_config`).
pub(crate) struct Stored {
    pub transports: Vec<String>,
    /// Android 15+: the picker previews were republished (ADR 0008 §6).
    pub preview_published: bool,
}

/// Check secret refs → normalize for the platform → prefetch images → serialize; unchanged
/// ([`AppliedConfigs`], else the stored bytes): `config_written(changed = false)`, `Skipped`; else store → `config_written` →
/// reload unless `skip_reload` → trace.
pub(crate) fn set_widget_config<R: Runtime>(
    w: &Widget<R>,
    req: ConfigWrite<'_>,
) -> Result<ApplyOutcome> {
    let ConfigWrite {
        group,
        scoped_id,
        config,
        sent,
        skip_reload,
    } = req;
    if scoped_id.is_empty() {
        return Err(Error::new("widget_id must not be empty"));
    }
    crate::normalize::check_secret_refs(config)?;
    w.remember_group(group);

    let ignored = match sent {
        Some(sent) => ignored_fields(sent, &serde_json::to_value(config)?),
        None => Vec::new(),
    };
    if !ignored.is_empty() {
        log::warn!(
            "widgets: config of {scoped_id}: fields no element of this version knows, not stored: {}",
            ignored.join(", ")
        );
    }

    let mut config =
        crate::normalize::normalize(config, crate::capabilities::WidgetPlatform::current()).config;
    crate::image_prefetch::prefetch_remote_images(&mut config);
    let json =
        serde_json::to_string(&config).map_err(|e| Error::new(format!("serialize config: {e}")))?;
    let compact: Value =
        serde_json::from_str(&json).map_err(|e| Error::new(format!("serialize config: {e}")))?;
    let hash = config_content_hash(&json);

    let applied = w.applied_configs();
    let writing = applied.writing.lock().unwrap();
    // The last config this process stored, else the store (a restart, another writer).
    let changed = !applied.is(group, scoped_id, hash)
        && w.get_items(&config_key(scoped_id), group)?.as_deref() != Some(json.as_str());
    if !changed {
        applied.record(group, scoped_id, hash);
        drop(writing);
        w.config_written(group, scoped_id, &compact, false);
        let outcome = ApplyOutcome {
            ignored,
            ..ApplyOutcome::unchanged(hash)
        };
        w.trace().push(TraceEvent::ConfigSet {
            widget_id: scoped_id.into(),
            nonce: 0,
            bytes: json.len(),
            changed: false,
            skip: Some(SkipReason::Unchanged { hash }),
        });
        w.trace().push(TraceEvent::Reload {
            performed: false,
            reason: outcome.reload.clone(),
        });
        return Ok(outcome);
    }

    crate::capabilities::log_capabilities(&config);
    let t0 = std::time::Instant::now();
    let stored = w.write_config(group, scoped_id, &json)?;
    applied.record(group, scoped_id, hash);
    drop(writing);
    let write_ms = t0.elapsed().as_millis() as u32;
    w.config_written(group, scoped_id, &compact, true);

    // Only the trace uses it: a store read (on Windows one right after the write, which
    // waits for the new file's on-access scan) is not paid without one.
    let nonce = if crate::trace::trace_enabled() {
        w.get_items("__meta_nonce__", group)
            .ok()
            .flatten()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    } else {
        0
    };
    w.trace().push(TraceEvent::ConfigSet {
        widget_id: scoped_id.into(),
        nonce,
        bytes: json.len(),
        changed: true,
        skip: None,
    });
    for name in &stored.transports {
        w.trace().push(TraceEvent::Write {
            transport: name.clone(),
            ok: true,
            duration_ms: write_ms,
            error: None,
        });
    }

    let reload = if skip_reload {
        ReloadOutcome::Skipped {
            why: "skip_reload".into(),
        }
    } else {
        w.reload(Reload::All)?
    };
    w.trace().push(TraceEvent::Reload {
        performed: matches!(reload, ReloadOutcome::Ok),
        reason: reload.clone(),
    });

    Ok(ApplyOutcome {
        written: true,
        reload,
        transports: stored.transports,
        skip: None,
        preview_published: stored.preview_published,
        ignored,
    })
}

/// Store `data` for `{{data.…}}` (`null` clears it). Unchanged data stores and reloads
/// nothing; the push to open windows (`data_written`) goes out for it only when
/// `push_unchanged` (the command and the Rust API, as a config's does; not a poll /
/// listen source, which would push every tick). Returns whether the stored data changed.
pub(crate) fn set_widget_data<R: Runtime>(
    w: &Widget<R>,
    group: &str,
    widget_id: &str,
    instance: Option<&str>,
    data: &Value,
    skip_reload: bool,
    push_unchanged: bool,
) -> Result<bool> {
    crate::group::validate_widget_id(widget_id)?;
    let instance = crate::group::validate_instance_id(instance)?;
    let key = data_key(widget_id, instance);
    let raw = if data.is_null() {
        String::new()
    } else {
        serde_json::to_string(data)?
    };
    if raw.len() > crate::resolve::MAX_SOURCE_BYTES {
        return Err(Error::new(format!(
            "widget data is {} bytes; the limit is {}",
            raw.len(),
            crate::resolve::MAX_SOURCE_BYTES
        )));
    }
    let changed = w.get_items(&key, group)?.as_deref() != Some(raw.as_str());
    if changed {
        w.write_delta(group, vec![(key, Some(raw))])?;
    }
    if changed || push_unchanged {
        w.data_written(group, widget_id, instance, data);
    }
    if changed && !skip_reload {
        reload_after_write(w);
    }
    Ok(changed)
}

/// Choices for the per-placement picker. Unchanged lists store and reload nothing.
/// Returns whether the stored list changed.
pub(crate) fn set_widget_instances<R: Runtime>(
    w: &Widget<R>,
    group: &str,
    widget_id: &str,
    list: &[WidgetInstanceOption],
) -> Result<bool> {
    crate::group::validate_widget_id(widget_id)?;
    use crate::limits::MAX_INSTANCES;
    if list.len() > MAX_INSTANCES {
        return Err(Error::new(format!(
            "at most {MAX_INSTANCES} instances per widget"
        )));
    }
    for i in list {
        if i.title.len() > 200 {
            return Err(Error::new("instance title is longer than 200 bytes"));
        }
        if crate::group::validate_instance_id(Some(&i.id))?.is_none() {
            return Err(Error::new("instance id must not be empty"));
        }
    }
    let key = instances_key(widget_id);
    let raw = serde_json::to_string(list)?;
    if w.get_items(&key, group)?.as_deref() == Some(raw.as_str()) {
        return Ok(false);
    }
    w.write_delta(group, vec![(key, Some(raw))])?;
    reload_after_write(w);
    Ok(true)
}

/// Reload every widget after a write (data, instances, state, images): the write stands
/// whatever the reload does, so a failed reload is logged, not an error, everywhere (ADR
/// 0012 K-fix notes). Config writes report theirs in `ApplyOutcome.reload` instead; the
/// explicit reload commands return it.
pub(crate) fn reload_after_write<R: Runtime>(w: &Widget<R>) {
    match w.reload(Reload::All) {
        Ok(ReloadOutcome::Failed { error }) => {
            log::warn!("widgets: reload after a write failed: {error}")
        }
        Err(e) => log::warn!("widgets: reload after a write failed: {e}"),
        Ok(_) => {}
    }
}

/// JSON pointers of the fields in `sent` that the typed config (`typed`, its serialized
/// form) dropped. A value the typed form omits as its default (`null`, `false`, `[]`, `{}`)
/// is not reported; arrays are compared item by item only when their lengths agree.
fn ignored_fields(sent: &Value, typed: &Value) -> Vec<String> {
    fn walk(sent: &Value, typed: &Value, path: &mut String, out: &mut Vec<String>) {
        match (sent, typed) {
            (Value::Object(s), Value::Object(t)) => {
                for (k, v) in s {
                    let len = path.len();
                    path.push('/');
                    path.push_str(&k.replace('~', "~0").replace('/', "~1"));
                    match t.get(k) {
                        Some(tv) => walk(v, tv, path, out),
                        None if !is_default(v) => out.push(path.clone()),
                        None => {}
                    }
                    path.truncate(len);
                }
            }
            (Value::Array(s), Value::Array(t)) if s.len() == t.len() => {
                for (i, (sv, tv)) in s.iter().zip(t).enumerate() {
                    let len = path.len();
                    path.push_str(&format!("/{i}"));
                    walk(sv, tv, path, out);
                    path.truncate(len);
                }
            }
            _ => {}
        }
    }
    fn is_default(v: &Value) -> bool {
        match v {
            Value::Null | Value::Bool(false) => true,
            Value::Array(a) => a.is_empty(),
            Value::Object(o) => o.is_empty(),
            _ => false,
        }
    }
    let mut out = Vec::new();
    walk(sent, typed, &mut String::new(), &mut out);
    out
}
