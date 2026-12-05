//! Placement lifecycle events (ADR 0008 §2): the diff between the placements the platform
//! lists now and the last snapshot the app acknowledged. No event queue: the snapshot is the
//! only stored state, owned by [`Tracker`](crate::lifecycle::Tracker).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::store::ActiveWidget;

/// Event name a sync emits, one per change: `{group, ...LifecycleEvent}`.
pub const EVENT: &str = "widget-lifecycle";
/// File (in the app data dir) holding the acknowledged snapshot of every group.
pub const ACK_FILE: &str = "widget-lifecycle-ack.json";

/// One placed widget as the snapshot keeps it, keyed by `placement`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    /// Logical widget id.
    pub widget_id: String,
    /// The placement's instance (Edit Widget choice, window instance), when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// Native placement id: Android `appWidgetId`, window label, Widgets Board id, Apple
    /// `kind|family#n`.
    pub placement: String,
    /// `small` | `medium` | `large` when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
}

/// What happened to a placement between two syncs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LifecycleKind {
    /// A placement the acked snapshot did not have.
    Added,
    /// An acked placement that is gone.
    Removed,
    /// Same placement, other size.
    Resized,
    /// Same placement, other widget id or instance.
    Reconfigured,
}

/// One change: the placement as it is now (as it was, for `removed`) and, for `resized` /
/// `reconfigured`, as it was acked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LifecycleEvent {
    /// Kind of change.
    pub kind: LifecycleKind,
    /// The placement.
    #[serde(flatten)]
    pub entry: Placement,
    /// The acked entry of a `resized` / `reconfigured` placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Placement>,
}

/// Live entries (those with a `placement`) as snapshot entries in placement order;
/// receipt-only ones drop out.
pub fn snapshot(live: &[ActiveWidget]) -> Vec<Placement> {
    let mut out: Vec<Placement> = live
        .iter()
        .filter_map(|a| {
            Some(Placement {
                widget_id: a.widget_id.clone(),
                instance: a.instance.clone(),
                placement: a.placement.clone()?,
                size: a.size.clone(),
            })
        })
        .collect();
    out.sort_by(|a, b| a.placement.cmp(&b.placement));
    out
}

fn by_key(list: &[Placement]) -> BTreeMap<&str, &Placement> {
    list.iter().map(|p| (p.placement.as_str(), p)).collect()
}

/// Events that turn `acked` into `current`, in placement key order. Whatever happened in
/// between is not seen: added then removed again is nothing.
pub fn diff(acked: &[Placement], current: &[Placement]) -> Vec<LifecycleEvent> {
    let (old, new) = (by_key(acked), by_key(current));
    let mut keys: Vec<&str> = old.keys().chain(new.keys()).copied().collect();
    keys.sort_unstable();
    keys.dedup();
    let mut out = Vec::new();
    let ev = |kind, entry: &Placement, previous: Option<&Placement>| LifecycleEvent {
        kind,
        entry: entry.clone(),
        previous: previous.cloned(),
    };
    for k in keys {
        match (old.get(k), new.get(k)) {
            (None, Some(n)) => out.push(ev(LifecycleKind::Added, n, None)),
            (Some(o), None) => out.push(ev(LifecycleKind::Removed, o, None)),
            (Some(o), Some(n)) => {
                if (&o.widget_id, &o.instance) != (&n.widget_id, &n.instance) {
                    out.push(ev(LifecycleKind::Reconfigured, n, Some(o)));
                }
                if o.size != n.size {
                    out.push(ev(LifecycleKind::Resized, n, Some(o)));
                }
            }
            (None, None) => {}
        }
    }
    out
}

/// `widget-lifecycle` payload: the event with its group.
pub fn payload(group: &str, event: &LifecycleEvent) -> serde_json::Value {
    let mut v = serde_json::to_value(event).unwrap_or_default();
    v["group"] = serde_json::Value::String(group.to_string());
    v
}

/// What a listener call does: count a listener, uncount one, or neither (a wake).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListenerChange {
    /// `onWidgetLifecycle` subscribed.
    Add,
    /// Its unlisten ran.
    Remove,
}

impl ListenerChange {
    /// `"add"` / `"remove"` / none.
    pub fn parse(raw: Option<&str>) -> crate::Result<Option<Self>> {
        match raw {
            None => Ok(None),
            Some("add") => Ok(Some(Self::Add)),
            Some("remove") => Ok(Some(Self::Remove)),
            Some(other) => Err(crate::Error::new(format!(
                "unknown listener change \"{other}\": \"add\" or \"remove\""
            ))),
        }
    }
}

/// Owner of the lifecycle state: listener counts per group and webview (the stream's gate,
/// ADR 0011 I5)
/// and the acked snapshot file. One sync at a time; the file is read once per process and
/// then kept in memory (this is its only writer), so a sync that finds nothing new does no
/// file I/O.
#[derive(Debug)]
pub struct Tracker {
    ack_path: Option<PathBuf>,
    /// group → webview label → listeners that webview's page counted in.
    listeners: Mutex<BTreeMap<String, BTreeMap<String, usize>>>,
    /// The ack file's content once read; held for a whole sync (the sync lock).
    acked: Mutex<Option<BTreeMap<String, Vec<Placement>>>>,
}

impl Tracker {
    /// Tracker acking into `<app_data>/widget-lifecycle-ack.json` (`None`: no app data dir,
    /// every sync fails).
    pub fn new(app_data: Option<&Path>) -> Self {
        Self {
            ack_path: app_data.map(|d| d.join(ACK_FILE)),
            listeners: Mutex::new(BTreeMap::new()),
            acked: Mutex::new(None),
        }
    }

    /// Count or uncount a listener of `group` in the page of `webview`.
    pub fn listen(&self, group: &str, webview: &str, change: ListenerChange) {
        let mut l = self.listeners.lock().unwrap();
        match change {
            ListenerChange::Add => {
                *l.entry(group.to_string())
                    .or_default()
                    .entry(webview.to_string())
                    .or_default() += 1
            }
            ListenerChange::Remove => {
                if let Some(by_view) = l.get_mut(group) {
                    if let Some(n) = by_view.get_mut(webview) {
                        *n -= 1;
                        if *n == 0 {
                            by_view.remove(webview);
                        }
                    }
                    if by_view.is_empty() {
                        l.remove(group);
                    }
                }
            }
        }
    }

    /// The page of `webview` went away (a reload / navigation started, or the webview was
    /// destroyed): its listeners are gone, whether or not it unlistened.
    pub fn forget_webview(&self, webview: &str) {
        let mut l = self.listeners.lock().unwrap();
        for by_view in l.values_mut() {
            by_view.remove(webview);
        }
        l.retain(|_, by_view| !by_view.is_empty());
    }

    /// The app exits: every listener is gone. Windows closing on the way out are reported
    /// at the next start (against the ack), not acked to a page that is going away.
    pub fn stop(&self) {
        self.listeners.lock().unwrap().clear();
    }

    /// Groups with at least one listener.
    pub fn listened_groups(&self) -> Vec<String> {
        self.listeners.lock().unwrap().keys().cloned().collect()
    }

    /// Whether `group` has a listener (the caller reads the live list only then).
    pub fn listened(&self, group: &str) -> bool {
        self.listeners.lock().unwrap().contains_key(group)
    }

    /// Read the live list (`current`), diff it against the acked snapshot of `group`, ack
    /// it and hand the events to `queue`, all under this owner's lock: two syncs at once
    /// cannot ack an older list after a newer one, and their events are queued in ack
    /// order. `queue` only queues (the caller holds the outbox back, ADR 0012: no event goes
    /// out under this lock); `current` may take the windows / store lock (lock order:
    /// `acked` → those). Without a listener of `group`: nothing read, acked or queued.
    /// Returns how many events were queued.
    pub fn sync(
        &self,
        group: &str,
        current: impl FnOnce() -> crate::Result<Vec<ActiveWidget>>,
        queue: impl FnOnce(&[LifecycleEvent]),
    ) -> crate::Result<usize> {
        let mut cache = self.acked.lock().unwrap();
        if !self.listened(group) {
            return Ok(0);
        }
        let path = self
            .ack_path
            .as_deref()
            .ok_or_else(|| crate::Error::new("lifecycle: no app data directory"))?;
        let now = snapshot(&current()?);
        let acked = cache.get_or_insert_with(|| read_acks(path));
        let events = diff(acked.get(group).map_or(&[][..], Vec::as_slice), &now);
        if events.is_empty() {
            return Ok(0);
        }
        let mut next = acked.clone();
        next.insert(group.to_string(), now);
        write_acks(path, &next)?;
        *acked = next;
        queue(&events);
        Ok(events.len())
    }
}

/// The ack file; missing or unreadable is "nothing acked" (everything is reported again).
fn read_acks(path: &Path) -> BTreeMap<String, Vec<Placement>> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Temp file + rename (ADR 0011 I4).
fn write_acks(path: &Path, acks: &BTreeMap<String, Vec<Placement>>) -> crate::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(acks)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}
