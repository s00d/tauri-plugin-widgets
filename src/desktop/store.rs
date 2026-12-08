//! The desktop store owner (ADR 0012 §1): the map per group, its lock, the macOS write
//! queue and transports, and the reloads. Nothing outside this file takes these locks.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::sync::Arc;
use std::sync::Mutex;
use tauri::{Manager, Runtime};

use super::Widget;
use crate::apply::ReloadOutcome;
use crate::config::WidgetsPluginConfig;
use crate::error::Error;
use crate::store::{self, DataMap};

#[cfg(target_os = "macos")]
use crate::transport::Transport;
#[cfg(target_os = "macos")]
use std::ffi::CString;

/// What a reload covers (port surface, ADR 0012 §2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reload {
    All,
    Kind(String),
}

/// The store of one app: the groups it knows and, per platform, what a write goes through.
pub(crate) struct Store {
    /// Groups a command or a receipt named: the tap poller drains each.
    pub(crate) known_groups: Mutex<Vec<String>>,
    /// Last map read whole per store file: stands in while the file does not parse. Never
    /// a write base (ADR 0011 I3); macOS caches per file in `macos_transport`.
    #[cfg(not(target_os = "macos"))]
    pub(crate) files: Mutex<HashMap<PathBuf, DataMap>>,
    /// Keeps this process's read-modify-writes apart (the file lock keeps others out).
    #[cfg(not(target_os = "macos"))]
    pub(crate) rmw: Mutex<()>,
    /// Host writes not yet in the App Group files, and the reloads after them (see
    /// [`PersistQueue`]).
    #[cfg(target_os = "macos")]
    pub(crate) persist: Arc<PersistQueue>,
    /// Last map read whole per group: stands in for reads while a transport is unreadable.
    /// Never a write base (ADR 0011 I3 / I4).
    #[cfg(target_os = "macos")]
    pub(crate) views: Mutex<HashMap<String, DataMap>>,
    /// Last sweep of the sibling transports per group (see [`Widget::sweep_due`]).
    #[cfg(target_os = "macos")]
    pub(crate) sibling_sweeps: Mutex<HashMap<String, std::time::Instant>>,
    /// Single Apple host transport (config-chosen).
    #[cfg(target_os = "macos")]
    pub(crate) driver: Arc<dyn Transport>,
    /// Where the macOS file transports live (read from the environment once at startup).
    #[cfg(target_os = "macos")]
    pub(crate) paths: crate::transport::StorePaths,
}

impl Store {
    /// The store of an app with `cfg`; `paths` places the macOS store files (tests), else
    /// [`crate::transport::StorePaths::from_env`]. Chooses the macOS transport driver.
    pub(crate) fn open(
        cfg: &WidgetsPluginConfig,
        paths: Option<crate::transport::StorePaths>,
    ) -> crate::Result<Self> {
        #[cfg(not(target_os = "macos"))]
        let _ = paths;
        #[cfg(target_os = "macos")]
        let paths = paths.unwrap_or_else(|| crate::transport::StorePaths::from_env(cfg));
        // An unsigned / ad-hoc dev build has no App Group container: fall back to the widget
        // extension's own container instead of aborting the whole app at startup.
        #[cfg(target_os = "macos")]
        let driver = match crate::transport::resolve_driver(cfg, &paths) {
            Ok(driver) => driver,
            Err(e) => {
                log::warn!(
                    "widgets: {e}\nFalling back to transport=widgetContainer (works for ad-hoc signed \
                     builds). Sign with a Team ID and App Groups for transport=appGroup."
                );
                crate::transport::build_driver(
                    crate::config::TransportKind::WidgetContainer,
                    cfg,
                    &paths,
                )?
            }
        };
        Ok(Store {
            known_groups: Mutex::new(store::initial_groups(cfg)),
            #[cfg(not(target_os = "macos"))]
            files: Mutex::new(HashMap::new()),
            #[cfg(not(target_os = "macos"))]
            rmw: Mutex::new(()),
            #[cfg(target_os = "macos")]
            persist: Arc::new(PersistQueue::default()),
            #[cfg(target_os = "macos")]
            views: Mutex::new(HashMap::new()),
            #[cfg(target_os = "macos")]
            sibling_sweeps: Mutex::new(HashMap::new()),
            #[cfg(target_os = "macos")]
            driver,
            #[cfg(target_os = "macos")]
            paths,
        })
    }
}

// ─── macOS helpers ────────────────────────────────────────────────────────────

/// Host writes waiting for the writer thread, per group, and the reloads after them.
/// Writes made while the writer is busy (a stalled Group Container call) fold into one
/// file write: latest value per key. Every write and reload gets a ticket in push order; a
/// reload runs once every write with an earlier ticket is written, before any later one, so
/// WidgetKit reads every write made before it (one mechanism for every reload, ADR 0012
/// structure 3) and a stream of later writes never holds it back. A waiter waits only for
/// what was pushed up to its ticket ([`Self::wait_through`]).
#[cfg(target_os = "macos")]
#[derive(Default)]
pub(crate) struct PersistQueue {
    jobs: Mutex<Jobs>,
    /// Keys the writer has taken but not written yet, per group, with the ticket of the
    /// oldest of them.
    inflight: Mutex<HashMap<String, Keys>>,
    changed: std::sync::Condvar,
    started: Mutex<bool>,
}

/// A group's unwritten keys (latest value per key) and the ticket of the oldest.
#[cfg(target_os = "macos")]
type Keys = (u64, Vec<(String, store::StoredValue)>);

#[cfg(target_os = "macos")]
#[derive(Default)]
struct Jobs {
    /// Last ticket handed out.
    ticket: u64,
    /// Queued writes per group: the ticket of the oldest, the keys.
    writes: HashMap<String, Keys>,
    /// Queued reloads with their tickets, oldest first.
    reloads: Vec<(u64, Reload)>,
    /// The lowest and highest ticket of the reloads running now.
    reloading: Option<(u64, u64)>,
    /// Failed reload runs (lowest, highest ticket, why), the last few.
    failed: std::collections::VecDeque<(u64, u64, String)>,
}

#[cfg(target_os = "macos")]
thread_local!(static ON_WRITER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// What the writer thread does next.
#[cfg(target_os = "macos")]
pub(crate) enum Work {
    Write(String),
    /// The reloads (scopes) and the lowest and highest of their tickets.
    Reload(Vec<Reload>, u64, u64),
}

#[cfg(target_os = "macos")]
impl PersistQueue {
    pub(crate) fn push(&self, group: &str, k: &str, v: store::StoredValue) {
        let mut jobs = self.jobs.lock().unwrap();
        jobs.ticket += 1;
        let ticket = jobs.ticket;
        let (_, keys) = jobs
            .writes
            .entry(group.to_string())
            .or_insert_with(|| (ticket, Vec::new()));
        keys.retain(|(old, _)| old != k);
        keys.push((k.to_string(), v));
        self.changed.notify_all();
    }

    /// Queue a reload after every write queued so far; its ticket.
    pub(crate) fn push_reload(&self, scope: Reload) -> u64 {
        let mut jobs = self.jobs.lock().unwrap();
        jobs.ticket += 1;
        let ticket = jobs.ticket;
        jobs.reloads.push((ticket, scope));
        self.changed.notify_all();
        ticket
    }

    /// Ticket of the oldest write queued or in flight.
    fn oldest_write(&self, jobs: &Jobs) -> Option<u64> {
        let inflight = self.inflight.lock().unwrap();
        jobs.writes
            .values()
            .chain(inflight.values())
            .map(|(t, _)| *t)
            .min()
    }

    /// Block until there is work, oldest ticket first: the group whose oldest write is
    /// next, or every reload pushed before the oldest write. A group counts as busy until
    /// [`Self::done`], a reload until [`Self::reloaded`].
    pub(crate) fn next(&self) -> Work {
        let mut jobs = self.jobs.lock().unwrap();
        loop {
            let oldest = self.oldest_write(&jobs).unwrap_or(u64::MAX);
            if jobs.reloads.first().is_some_and(|(t, _)| *t < oldest) {
                let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut jobs.reloads)
                    .into_iter()
                    .partition(|(t, _)| *t < oldest);
                jobs.reloads = later;
                let (lo, hi) = (due[0].0, due[due.len() - 1].0);
                jobs.reloading = Some((lo, hi));
                return Work::Reload(due.into_iter().map(|(_, r)| r).collect(), lo, hi);
            }
            let next = jobs
                .writes
                .iter()
                .min_by_key(|(_, (t, _))| *t)
                .map(|(g, _)| g.clone());
            if let Some(group) = next {
                let keys = jobs.writes.remove(&group).unwrap_or_default();
                self.inflight.lock().unwrap().insert(group.clone(), keys);
                return Work::Write(group);
            }
            jobs = self.changed.wait(jobs).unwrap();
        }
    }

    pub(crate) fn done(&self, group: &str) {
        let _jobs = self.jobs.lock().unwrap();
        self.inflight.lock().unwrap().remove(group);
        self.changed.notify_all();
    }

    /// The reloads with tickets `lo..=hi` ran; `failed`: why they did not.
    pub(crate) fn reloaded(&self, lo: u64, hi: u64, failed: Option<String>) {
        let mut jobs = self.jobs.lock().unwrap();
        jobs.reloading = None;
        if let Some(why) = failed {
            // ponytail: the last 16 failed runs; a waiter that sleeps through more than
            // that reads its reload as ok. Keep them per waiter if that ever matters.
            if jobs.failed.len() == 16 {
                jobs.failed.pop_front();
            }
            jobs.failed.push_back((lo, hi, why));
        }
        self.changed.notify_all();
    }

    /// Unwritten host keys of `group`, oldest first (in flight, then queued).
    pub(crate) fn unwritten(&self, group: &str) -> Vec<(String, store::StoredValue)> {
        let jobs = self.jobs.lock().unwrap();
        let mut out = self.in_flight(group);
        if let Some((_, keys)) = jobs.writes.get(group) {
            out.extend(keys.iter().cloned());
        }
        out
    }

    /// Keys the writer took for `group` and has not written, minus forgotten ones.
    pub(crate) fn in_flight(&self, group: &str) -> Vec<(String, store::StoredValue)> {
        self.inflight
            .lock()
            .unwrap()
            .get(group)
            .map(|(_, keys)| keys.clone())
            .unwrap_or_default()
    }

    /// A newer host write of `key` went to the files directly: drop the queued one.
    pub(crate) fn forget(&self, group: &str, key: &str) {
        let mut jobs = self.jobs.lock().unwrap();
        if let Some((_, keys)) = jobs.writes.get_mut(group) {
            keys.retain(|(k, _)| k != key);
        }
        if let Some((_, keys)) = self.inflight.lock().unwrap().get_mut(group) {
            keys.retain(|(k, _)| k != key);
        }
    }

    pub(crate) fn overlay(&self, group: &str, map: &mut DataMap) {
        for (k, v) in self.unwritten(group) {
            map.insert(k, v);
        }
    }

    /// The last ticket handed out (everything pushed so far).
    pub(crate) fn last_ticket(&self) -> u64 {
        self.jobs.lock().unwrap().ticket
    }

    /// Wait until every write and reload with a ticket up to `ticket` is done (later ones
    /// are not waited for); why the reload of `ticket` failed, if it was one and did. On
    /// the writer thread (a Rust `widget-reload` listener that reloads or flushes) it does
    /// not wait: the work only queues and runs next, as the outbox does for re-entry.
    pub(crate) fn wait_through(&self, ticket: u64) -> Option<String> {
        if ON_WRITER.with(std::cell::Cell::get) {
            return None;
        }
        let mut jobs = self.jobs.lock().unwrap();
        while self.oldest_write(&jobs).is_some_and(|t| t <= ticket)
            || jobs.reloads.first().is_some_and(|(t, _)| *t <= ticket)
            || jobs.reloading.is_some_and(|(lo, _)| lo <= ticket)
        {
            jobs = self.changed.wait(jobs).unwrap();
        }
        jobs.failed
            .iter()
            .find(|(lo, hi, _)| (*lo..=*hi).contains(&ticket))
            .map(|(_, _, why)| why.clone())
    }
}

#[cfg(target_os = "macos")]
extern "C" {
    fn macos_widget_reload_all() -> bool;
    fn macos_widget_reload_kind(kind: *const std::ffi::c_char) -> bool;
}

pub(crate) fn atomic_write(path: &PathBuf, data: &[u8]) -> std::io::Result<()> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = path.with_extension(format!("tmp.{}.{}", std::process::id(), nanos));
    fs::write(&tmp, data)?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// The store file as it is now: missing → empty map; one that does not parse (a write in
/// progress by an old provider, damage) → error, never an empty map (ADR 0011 I4).
#[cfg(not(target_os = "macos"))]
fn read_store_file(path: &std::path::Path) -> crate::Result<DataMap> {
    #[cfg(feature = "test-support")]
    crate::test_support::count_store_read(path);
    match fs::read_to_string(path) {
        Ok(s) => store::parse_store_map(&s)
            .map_err(|e| Error::Io(format!("{}: unreadable store file: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DataMap::new()),
        Err(e) => Err(Error::Io(e.to_string())),
    }
}

/// The one Windows store file, as WidgetProvider `Store.DefaultPath` finds it so the
/// Widgets Board sees host writes: `TAURI_WIDGETS_DATA` / `WIDGET_DATA_DIR` (a dir or a
/// `.json`), else `%LOCALAPPDATA%` (else `fallback`) `/tauri-plugin-widgets/widget_data.json`.
/// Its folder is created. `None` with neither `LOCALAPPDATA` nor `fallback`.
#[cfg(target_os = "windows")]
pub(crate) fn windows_store_path(fallback: Option<PathBuf>) -> crate::Result<Option<PathBuf>> {
    let path = ["TAURI_WIDGETS_DATA", "WIDGET_DATA_DIR"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .map(|v| v.trim().to_string())
        .find(|v| !v.is_empty())
        .map(|p| {
            if p.to_ascii_lowercase().ends_with(".json") {
                PathBuf::from(p)
            } else {
                PathBuf::from(p).join("widget_data.json")
            }
        })
        .or_else(|| {
            std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .ok()
                .or(fallback)
                .map(|l| l.join("tauri-plugin-widgets").join("widget_data.json"))
        });
    if let Some(parent) = path.as_ref().and_then(|p| p.parent()) {
        fs::create_dir_all(parent)?;
    }
    Ok(path)
}

/// One read-modify-write of the Windows store file outside the app's [`Widget`] (the
/// provider's helper process, the host's start): the provider's lock held around read →
/// `f` → write. An empty delta writes nothing.
#[cfg(target_os = "windows")]
pub(crate) fn windows_store_rmw(
    path: &std::path::Path,
    f: impl FnOnce(&DataMap) -> store::Delta,
) -> crate::Result<()> {
    let _lock = windows_store_lock(path)?;
    let mut map = read_store_file(path)?;
    let delta = f(&map);
    if delta.is_empty() {
        return Ok(());
    }
    store::apply_delta(&mut map, &delta);
    store::touch_meta(&mut map);
    let json = serde_json::to_string_pretty(&map)?;
    atomic_write(&path.to_path_buf(), json.as_bytes())?;
    Ok(())
}

/// Hold `{widget_data.json}.lock` exclusively, as `WidgetStore.WithFileLock` of the
/// Widgets Board provider does (no sharing: a second open fails while one is held).
#[cfg(target_os = "windows")]
fn windows_store_lock(path: &std::path::Path) -> crate::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| Error::Io(e.to_string()))?;
    }
    let lock_path = PathBuf::from(format!("{}.lock", path.display()));
    let mut last_err = None;
    for _ in 0..100 {
        match fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0) // FILE_SHARE_NONE
            .open(&lock_path)
        {
            Ok(f) => return Ok(f),
            // ERROR_SHARING_VIOLATION (32) while the provider holds the lock.
            Err(e) if e.raw_os_error() == Some(32) => {
                last_err = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => return Err(Error::Io(e.to_string())),
        }
    }
    Err(Error::Io(
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "widget_data.json.lock busy".into()),
    ))
}

impl<R: Runtime> Widget<R> {
    pub(crate) fn remember_group(&self, group: &str) {
        let mut groups = self.store.known_groups.lock().unwrap();
        if !groups.iter().any(|g| g == group) {
            groups.push(group.to_string());
        }
    }

    /// The store file (Windows, Linux; macOS stores through its transports).
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn storage_path(&self, group: &str) -> crate::Result<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            let _ = group; // single shared widget_data.json — group lives in map keys
            if let Some(path) = windows_store_path(None)? {
                return Ok(path);
            }
            let base = self
                .app
                .path()
                .app_data_dir()
                .map_err(|e| Error::Io(e.to_string()))?;
            Ok(windows_store_path(Some(base))?.expect("a base dir gives a path"))
        }

        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        {
            let base = self
                .app
                .path()
                .app_data_dir()
                .map_err(|e| Error::Io(e.to_string()))?;
            let dir = base.join("widgets");
            if !dir.exists() {
                fs::create_dir_all(&dir)?;
            }
            // validate_group already limits the charset; keep '-' so `a-b` and `a_b` differ.
            let safe: String = group
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == '.' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            Ok(dir.join(format!("{safe}.json")))
        }
    }

    /// The one read-modify-write of `group`'s store (ADR 0011 I1–I3): lock → read the
    /// freshest map → `f` computes a delta → write that delta onto the map just read, with
    /// `nonce = max(every map read) + 1` → unlock. No in-memory map is ever the base of a
    /// write. An empty delta writes nothing. Returns what `f` returned.
    ///
    /// macOS: under [`crate::macos_transport::with_store_lock`] (the extension's `flock`);
    /// `f` also sees host writes still queued for the writer thread and, when a sibling
    /// sweep is due, the taps on the sibling transports, which the write then empties.
    #[cfg(target_os = "macos")]
    pub(crate) fn store_rmw<T>(
        &self,
        group: &str,
        f: impl FnOnce(&DataMap) -> crate::Result<(store::Delta, T)>,
    ) -> crate::Result<T> {
        crate::macos_transport::with_store_lock(&self.store.paths, group, || {
            // An unreadable working transport is not an empty one: no write (ADR 0011 I4).
            let maps = self.hot_maps(group)?;
            let mut top = maps.iter().map(store::map_nonce).max().unwrap_or(0);
            let mut base = store::pick_freshest(maps);
            let mut view = base.clone();
            let sweep = self.sweep_due(group);
            if sweep {
                let all = crate::macos_transport::all_transports(&self.store.paths, group);
                top = top.max(crate::macos_transport::max_nonce_in(&all));
                crate::macos_transport::merge_pending_in(&mut view, &all);
            }
            self.store.persist.overlay(group, &mut view);
            let (delta, out) = f(&view)?;
            if delta.is_empty() {
                return Ok(out);
            }
            if sweep {
                // The extension fans every tap out to every transport: fold the siblings'
                // into the working map and empty them (nonce 0), then apply the delta.
                crate::macos_transport::clear_sibling_transports(
                    &self.store.paths,
                    group,
                    self.store.driver.name(),
                    &mut base,
                );
            }
            store::apply_delta(&mut base, &delta);
            store::touch_meta_above(&mut base, top);
            self.store.driver.write(&base)?;
            Ok(out)
        })
    }

    /// Windows: under `widget_data.json.lock` (the Widgets Board provider's lock); Linux:
    /// one process, one mutex. The file is read under the lock, never from the cache.
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn store_rmw<T>(
        &self,
        group: &str,
        f: impl FnOnce(&DataMap) -> crate::Result<(store::Delta, T)>,
    ) -> crate::Result<T> {
        let path = self.storage_path(group)?;
        let _one = self.store.rmw.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(target_os = "windows")]
        let _lock = windows_store_lock(&path)?;
        let mut map = read_store_file(&path)?;
        let (delta, out) = f(&map)?;
        if delta.is_empty() {
            return Ok(out);
        }
        store::apply_delta(&mut map, &delta);
        store::touch_meta(&mut map);
        let json = serde_json::to_string_pretty(&map)?;
        atomic_write(&path, json.as_bytes())?;
        self.store.files.lock().unwrap().insert(path, map);
        Ok(out)
    }

    /// Change `group`'s store in one read-modify-write: `f` gets the current map and
    /// returns the keys to set (`Some`) or remove (`None`). Use it for every change that
    /// depends on stored values (`$inc`, queues): nothing another writer stores in between
    /// is lost (ADR 0011 I1). Emits `widget-update` when something changed.
    pub fn update_items(
        &self,
        group: &str,
        f: impl FnOnce(&DataMap) -> store::Delta,
    ) -> crate::Result<()> {
        self.remember_group(group);
        let changed = self.store_rmw(group, |map| {
            let delta = f(map);
            for (k, _) in &delta {
                self.applied_configs.forget_key(group, k);
            }
            // A queued host write of these keys is older than this change.
            #[cfg(target_os = "macos")]
            for (k, _) in &delta {
                self.store.persist.forget(group, k);
            }
            let changed = !delta.is_empty();
            Ok((delta, changed))
        })?;
        if changed {
            self.send([crate::outbox::Outgoing::new("widget-update", group)]);
        }
        Ok(())
    }

    /// The maps of `group`'s working transports; `Err(Io)` when one exists but does not
    /// read (macOS).
    #[cfg(target_os = "macos")]
    fn hot_maps(&self, group: &str) -> crate::Result<Vec<DataMap>> {
        let mut maps = Vec::new();
        for t in self.hot_transports(group) {
            match t.read_checked() {
                crate::transport::Read::Map(m) => maps.push(m),
                crate::transport::Read::Missing => {}
                crate::transport::Read::Unreadable(e) => {
                    return Err(Error::Io(format!(
                        "the {} store of '{group}' is unreadable: {e}",
                        t.name()
                    )))
                }
            }
        }
        Ok(maps)
    }

    /// macOS: the freshest working transport plus host writes still queued. `strict`: an
    /// unreadable transport is an error; else the last map read stands in.
    #[cfg(target_os = "macos")]
    fn view(&self, group: &str, strict: bool) -> crate::Result<DataMap> {
        // Unwritten keys first: a key the writer finishes after this snapshot is in the
        // files read next; taken after the read, it could be in neither.
        let unwritten = self.store.persist.unwritten(group);
        let mut map = match self.hot_maps(group) {
            Ok(maps) => {
                let map = store::pick_freshest(maps);
                let mut views = self.store.views.lock().unwrap();
                views.insert(group.to_string(), map.clone());
                map
            }
            Err(e) if strict => return Err(e),
            Err(e) => self
                .store
                .views
                .lock()
                .unwrap()
                .get(group)
                .cloned()
                .ok_or(e)?,
        };
        map.extend(unwritten);
        Ok(map)
    }

    /// The current map for reading: macOS the freshest working transport plus host writes
    /// still queued (an unreadable transport: the last map read); elsewhere the store file.
    pub(crate) fn read_view(&self, group: &str) -> crate::Result<DataMap> {
        #[cfg(target_os = "macos")]
        return self.view(group, false);
        #[cfg(not(target_os = "macos"))]
        {
            // Read every time: NTFS stamps a write with a coarse clock, so `(mtime, len)`
            // misses a same-size write in the same tick. A file that does not parse (an old
            // provider's write in progress) is "unknown": the last good map stands in.
            let path = self.storage_path(group)?;
            match read_store_file(&path) {
                Ok(map) => {
                    self.store.files.lock().unwrap().insert(path, map.clone());
                    Ok(map)
                }
                Err(e) => self
                    .store
                    .files
                    .lock()
                    .unwrap()
                    .get(&path)
                    .cloned()
                    .ok_or(e),
            }
        }
    }

    /// Transports a hot path (every write, every tap poll) reads: the working channel, chosen
    /// once at startup, for its App Group; every transport for another group.
    #[cfg(target_os = "macos")]
    pub(crate) fn hot_transports(&self, group: &str) -> Vec<Arc<dyn Transport>> {
        if self.default_group() == Some(group) {
            vec![self.store.driver.clone()]
        } else {
            crate::macos_transport::all_transports(&self.store.paths, group)
        }
    }

    /// Whether the sibling transports of `group` are due a sweep (fold in their taps, then
    /// empty them). The extension fans each tap out to every transport, so siblings collect
    /// copies the host never reads; sweeping them at most every 30 s keeps them small without
    /// touching every channel at every write / poll.
    #[cfg(target_os = "macos")]
    #[cfg_attr(not(feature = "test-support"), allow(dead_code))]
    pub(crate) fn expire_sweeps(&self) {
        self.store.sibling_sweeps.lock().unwrap().clear();
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn sweep_due(&self, group: &str) -> bool {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(30);
        let mut last = self.store.sibling_sweeps.lock().unwrap();
        let now = std::time::Instant::now();
        if last
            .get(group)
            .is_some_and(|t| now.duration_since(*t) < EVERY)
        {
            return false;
        }
        last.insert(group.to_string(), now);
        true
    }

    pub fn set_items(&self, key: &str, value: &str, group: &str) -> crate::Result<bool> {
        self.remember_group(group);
        // Encoded once, here (ADR 0015): the queue, the files and the "unchanged?" check
        // all hold the stored form.
        let value = store::StoredValue::encode(value)?;
        // macOS: files from the writer thread (`PersistQueue`): any file operation in a
        // Group Container can stall for 5 s, which must not block a command (an island
        // frame, a live widget). A constant write reads nothing, so it may wait there; the
        // writer applies it as a delta under the lock.
        // An unreadable store refuses the write here, not later in the writer thread.
        #[cfg(target_os = "macos")]
        {
            if self.view(group, true)?.get(key) == Some(&value) {
                return Ok(true);
            }
            self.applied_configs.forget_key(group, key);
            self.store.persist.push(group, key, value);
            self.start_writer();
            self.send([crate::outbox::Outgoing::new("widget-update", group)]);
            Ok(true)
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.update_items(group, |map| {
                if map.get(key) == Some(&value) {
                    Vec::new()
                } else {
                    vec![(key.to_string(), Some(value))]
                }
            })?;
            Ok(true)
        }
    }

    /// [`Self::set_items`] for several keys. Windows / Linux: one read-modify-write (an
    /// activity frame's keys: each read of the file just written waits for its on-access
    /// scan on Windows); macOS: the queued writes of `set_items`.
    pub(crate) fn set_items_many(
        &self,
        items: &[(String, String)],
        group: &str,
    ) -> crate::Result<()> {
        #[cfg(target_os = "macos")]
        for (k, v) in items {
            self.set_items(k, v, group)?;
        }
        #[cfg(not(target_os = "macos"))]
        {
            let items = items
                .iter()
                .map(|(k, v)| Ok((k.clone(), store::StoredValue::encode(v)?)))
                .collect::<crate::Result<Vec<_>>>()?;
            self.update_items(group, |map| {
                items
                    .into_iter()
                    .filter(|(k, v)| map.get(k) != Some(v))
                    .map(|(k, v)| (k, Some(v)))
                    .collect()
            })?;
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn start_writer(&self) {
        if !std::mem::replace(&mut *self.store.persist.started.lock().unwrap(), true) {
            let app = self.app.clone();
            let queue = self.store.persist.clone();
            std::thread::spawn(move || loop {
                ON_WRITER.with(|w| w.set(true));
                let work = queue.next();
                let Some(widget) = app.try_state::<Widget<R>>() else {
                    // Keep the queue moving: a waiter must not hang on an app being torn down.
                    match work {
                        Work::Write(group) => queue.done(&group),
                        Work::Reload(_, lo, hi) => queue.reloaded(lo, hi, None),
                    }
                    continue;
                };
                match work {
                    Work::Write(group) => widget.inner().write_job(&group),
                    Work::Reload(scopes, lo, hi) => {
                        let failed = widget.inner().run_reloads(&scopes).err();
                        queue.reloaded(lo, hi, failed.map(|e| e.to_string()));
                    }
                }
            });
        }
    }

    /// Write every queued host key of `group` to the App Group files (a delta onto the
    /// freshest map under the lock).
    // ponytail: a write that fails here (the store became unreadable after `set_items`
    // checked it) is logged and dropped; keep it queued if that ever matters.
    #[cfg(target_os = "macos")]
    fn write_job(&self, group: &str) {
        // Read under the lock: a drain or `update_items` may have superseded a key since
        // (see `forget`).
        let res = self.store_rmw(group, |_| {
            let delta = self
                .store
                .persist
                .in_flight(group)
                .into_iter()
                .map(|(k, v)| (k, Some(v)))
                .collect();
            Ok((delta, ()))
        });
        if let Err(e) = res {
            log::warn!("widget store write for '{group}' failed: {e}");
        }
        self.store.persist.done(group);
    }

    /// The reloads themselves (`widget-reload`, then WidgetKit): one of all, else each kind.
    fn run_reloads(&self, scopes: &[Reload]) -> crate::Result<()> {
        let all = [Reload::All];
        let scopes = if scopes.contains(&Reload::All) {
            &all[..]
        } else {
            scopes
        };
        for scope in scopes {
            self.send([crate::outbox::Outgoing::new(
                "widget-reload",
                match scope {
                    Reload::All => "all",
                    Reload::Kind(k) => k.as_str(),
                },
            )]);
            #[cfg(target_os = "macos")]
            {
                let ok = match scope {
                    Reload::All => unsafe { macos_widget_reload_all() },
                    Reload::Kind(k) => {
                        let c = CString::new(k.as_str()).map_err(|_| {
                            Error::new("reload_timelines: kind contains a NUL byte")
                        })?;
                        unsafe { macos_widget_reload_kind(c.as_ptr()) }
                    }
                };
                if !ok {
                    return Err(Error::Unsupported(
                        "WidgetKit reload needs macOS 11+".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// The one reload path (ADR 0012 structure 3). macOS: a job on the write queue that runs
    /// after every write queued before it, waited for (WidgetKit reads the files at once);
    /// writes queued after it are neither waited for nor run first.
    fn reload_scope(&self, scope: Reload) -> crate::Result<()> {
        #[cfg(target_os = "macos")]
        {
            if let Reload::Kind(k) = &scope {
                if k.contains('\0') {
                    return Err(Error::new("reload_timelines: kind contains a NUL byte"));
                }
            }
            let ticket = self.store.persist.push_reload(scope);
            self.start_writer();
            match self.store.persist.wait_through(ticket) {
                None => Ok(()),
                Some(why) => Err(Error::Unsupported(why)),
            }
        }
        #[cfg(not(target_os = "macos"))]
        self.run_reloads(&[scope])
    }

    /// Wait until every write and reload queued so far is done (tests, app exit).
    #[cfg(target_os = "macos")]
    pub fn flush_store(&self) {
        let ticket = self.store.persist.last_ticket();
        self.store.persist.wait_through(ticket);
    }

    /// The value of `key`, decoded: no envelope reaches JS (ADR 0015). A broken envelope
    /// is an error.
    pub fn get_items(&self, key: &str, group: &str) -> crate::Result<Option<String>> {
        self.read_view(group)?
            .get(key)
            .map(|v| v.text().map(|t| t.into_owned()))
            .transpose()
    }

    pub fn reload_all_timelines(&self) -> crate::Result<bool> {
        self.reload_scope(Reload::All).map(|()| true)
    }

    pub fn reload_timelines(&self, of_kind: &str) -> crate::Result<bool> {
        self.reload_scope(Reload::Kind(of_kind.to_string()))
            .map(|()| true)
    }

    /// Names of transports that hold the current map after a write.
    pub(crate) fn written_transport_names(&self, group: &str) -> Vec<String> {
        #[cfg(target_os = "macos")]
        {
            let _ = group;
            vec![self.store.driver.name().to_string()]
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = group;
            vec!["file".into()]
        }
    }
}

// ---- port surface (ADR 0012 §2), with today's behaviour --------------------------------

// Called by the shared write core (`crate::write`).
impl<R: Runtime> Widget<R> {
    /// Apply `delta` to `group`'s store in one read-modify-write; the transports written.
    pub(crate) fn write_delta(
        &self,
        group: &str,
        delta: store::TextDelta,
    ) -> crate::Result<Vec<String>> {
        let delta = store::encode_delta(delta)?;
        self.update_items(group, |_| delta)?;
        Ok(self.written_transport_names(group))
    }

    /// Store a config's JSON under `config:{scoped_id}`; the transports written.
    pub(crate) fn store_config(
        &self,
        group: &str,
        scoped_id: &str,
        json: &str,
    ) -> crate::Result<Vec<String>> {
        self.set_items(&store::config_key(scoped_id), json, group)?;
        Ok(self.written_transport_names(group))
    }

    /// Reload the native widgets of `scope` through the one reload path.
    pub(crate) fn reload(&self, scope: Reload) -> crate::Result<ReloadOutcome> {
        Ok(match self.reload_scope(scope) {
            Ok(_) => ReloadOutcome::Ok,
            Err(e) => ReloadOutcome::Failed {
                error: e.to_string(),
            },
        })
    }
}
