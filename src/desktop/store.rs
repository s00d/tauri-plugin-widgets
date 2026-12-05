//! The desktop store owner (ADR 0012 §1): the map per group, its lock, the macOS write
//! queue and transports, and the reloads. Nothing outside this file takes these locks.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::sync::Arc;
use std::sync::Mutex;
use tauri::{Emitter, Manager, Runtime};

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
#[allow(dead_code)] // K4 / K5 call it through the port surface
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
    /// Host writes not yet in the App Group files (see [`PersistQueue`]).
    #[cfg(target_os = "macos")]
    pub(crate) persist: Arc<PersistQueue>,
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
        // An unsigned / ad-hoc dev build has no App Group container: fall back to the widget
        // extension's own container instead of aborting the whole app at startup.
        #[cfg(target_os = "macos")]
        let paths = paths.unwrap_or_else(|| crate::transport::StorePaths::from_env(cfg));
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
            sibling_sweeps: Mutex::new(HashMap::new()),
            #[cfg(target_os = "macos")]
            driver,
            #[cfg(target_os = "macos")]
            paths,
        })
    }
}

// ─── macOS helpers ────────────────────────────────────────────────────────────

/// Host writes waiting for the writer thread, per group. Writes made while the writer
/// is busy (a stalled Group Container call) fold into one file write: latest value per
/// key, one reload.
#[cfg(target_os = "macos")]
#[derive(Default)]
pub(crate) struct PersistQueue {
    jobs: Mutex<HashMap<String, PersistJob>>,
    /// Keys the writer has taken but not written yet, per group.
    inflight: Mutex<HashMap<String, Vec<(String, String)>>>,
    changed: std::sync::Condvar,
    started: Mutex<bool>,
}

#[cfg(target_os = "macos")]
#[derive(Default)]
pub(crate) struct PersistJob {
    keys: Vec<(String, String)>,
    reload: bool,
}

#[cfg(target_os = "macos")]
impl PersistQueue {
    pub(crate) fn push(&self, group: &str, kv: Option<(&str, &str)>, reload: bool) {
        let mut jobs = self.jobs.lock().unwrap();
        let job = jobs.entry(group.to_string()).or_default();
        if let Some((k, v)) = kv {
            job.keys.retain(|(old, _)| old != k);
            job.keys.push((k.to_string(), v.to_string()));
        }
        job.reload |= reload;
        self.changed.notify_all();
    }

    /// Block until a group has work; it counts as busy until [`Self::done`].
    pub(crate) fn next(&self) -> (String, PersistJob) {
        let mut jobs = self.jobs.lock().unwrap();
        loop {
            if let Some(group) = jobs.keys().next().cloned() {
                let job = jobs.remove(&group).unwrap_or_default();
                self.inflight
                    .lock()
                    .unwrap()
                    .insert(group.clone(), job.keys.clone());
                return (group, job);
            }
            jobs = self.changed.wait(jobs).unwrap();
        }
    }

    pub(crate) fn done(&self, group: &str) {
        let _jobs = self.jobs.lock().unwrap();
        self.inflight.lock().unwrap().remove(group);
        self.changed.notify_all();
    }

    /// Unwritten host keys of `group`, oldest first (in flight, then queued).
    pub(crate) fn unwritten(&self, group: &str) -> Vec<(String, String)> {
        let jobs = self.jobs.lock().unwrap();
        let mut out = self
            .inflight
            .lock()
            .unwrap()
            .get(group)
            .cloned()
            .unwrap_or_default();
        if let Some(job) = jobs.get(group) {
            out.extend(job.keys.iter().cloned());
        }
        out
    }

    /// Keys the writer took for `group` and has not written, minus forgotten ones.
    pub(crate) fn in_flight(&self, group: &str) -> Vec<(String, String)> {
        self.inflight
            .lock()
            .unwrap()
            .get(group)
            .cloned()
            .unwrap_or_default()
    }

    /// A newer host write of `key` went to the files directly: drop the queued one.
    pub(crate) fn forget(&self, group: &str, key: &str) {
        let mut jobs = self.jobs.lock().unwrap();
        if let Some(job) = jobs.get_mut(group) {
            job.keys.retain(|(k, _)| k != key);
        }
        if let Some(keys) = self.inflight.lock().unwrap().get_mut(group) {
            keys.retain(|(k, _)| k != key);
        }
    }

    pub(crate) fn overlay(&self, group: &str, map: &mut DataMap) {
        for (k, v) in self.unwritten(group) {
            map.insert(k, v);
        }
    }

    pub(crate) fn wait_idle(&self) {
        let mut jobs = self.jobs.lock().unwrap();
        while !jobs.is_empty() || !self.inflight.lock().unwrap().is_empty() {
            jobs = self.changed.wait(jobs).unwrap();
        }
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
    match fs::read_to_string(path) {
        Ok(s) => serde_json::from_str(&s)
            .map_err(|e| Error::Io(format!("{}: unreadable store file: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DataMap::new()),
        Err(e) => Err(Error::Io(e.to_string())),
    }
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
            // Align with WidgetProvider Store.DefaultPath so Widgets Board sees host writes.
            for key in ["TAURI_WIDGETS_DATA", "WIDGET_DATA_DIR"] {
                if let Ok(env_path) = std::env::var(key) {
                    let p = env_path.trim();
                    if !p.is_empty() {
                        let path = if p.to_ascii_lowercase().ends_with(".json") {
                            PathBuf::from(p)
                        } else {
                            PathBuf::from(p).join("widget_data.json")
                        };
                        if let Some(parent) = path.parent() {
                            if !parent.exists() {
                                fs::create_dir_all(parent)?;
                            }
                        }
                        return Ok(path);
                    }
                }
            }
            let local = std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .or_else(|_| {
                    self.app
                        .path()
                        .app_data_dir()
                        .map_err(|e| Error::Io(e.to_string()))
                })?;
            let dir = local.join("tauri-plugin-widgets");
            if !dir.exists() {
                fs::create_dir_all(&dir)?;
            }
            let _ = group; // single shared widget_data.json — group lives in map keys
            Ok(dir.join("widget_data.json"))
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
            let hot = self.hot_transports(group);
            let maps: Vec<DataMap> = hot.iter().filter_map(|t| t.read()).collect();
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

    /// The current map for reading: macOS the freshest working transport plus host writes
    /// still queued; elsewhere the store file.
    pub(crate) fn read_view(&self, group: &str) -> crate::Result<DataMap> {
        #[cfg(target_os = "macos")]
        {
            // Unwritten keys first: a key the writer finishes after this snapshot is in the
            // files read next; taken after the read, it could be in neither.
            let unwritten = self.store.persist.unwritten(group);
            let mut map = store::pick_freshest(
                self.hot_transports(group)
                    .iter()
                    .filter_map(|t| t.read())
                    .collect::<Vec<_>>(),
            );
            map.extend(unwritten);
            Ok(map)
        }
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
        // macOS: files from the writer thread (`PersistQueue`): any file operation in a
        // Group Container can stall for 5 s, which must not block a command (an island
        // frame, a live widget). A constant write reads nothing, so it may wait there; the
        // writer applies it as a delta under the lock.
        #[cfg(target_os = "macos")]
        {
            if self.read_view(group)?.get(key).map(String::as_str) == Some(value) {
                return Ok(true);
            }
            self.queue_persist(group, Some((key, value)), false);
            self.send([crate::outbox::Outgoing::new("widget-update", group)]);
            Ok(true)
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.update_items(group, |map| {
                if map.get(key).map(String::as_str) == Some(value) {
                    Vec::new()
                } else {
                    vec![(key.to_string(), Some(value.to_string()))]
                }
            })?;
            Ok(true)
        }
    }

    /// Hand a host write (and / or a WidgetKit reload) to the writer thread.
    #[cfg(target_os = "macos")]
    pub(crate) fn queue_persist(&self, group: &str, kv: Option<(&str, &str)>, reload: bool) {
        self.store.persist.push(group, kv, reload);
        if !std::mem::replace(&mut *self.store.persist.started.lock().unwrap(), true) {
            let app = self.app.clone();
            let queue = self.store.persist.clone();
            std::thread::spawn(move || loop {
                let (group, job) = queue.next();
                let Some(widget) = app.try_state::<Widget<R>>() else {
                    continue;
                };
                widget.inner().write_job(&group, job);
            });
        }
    }

    /// Write every queued host key of `group` to the App Group files (a delta onto the
    /// freshest map under the lock), then reload.
    #[cfg(target_os = "macos")]
    fn write_job(&self, group: &str, job: PersistJob) {
        if !job.keys.is_empty() {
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
        }
        self.store.persist.done(group);
        if job.reload {
            let _ = self.reload_all_timelines_now();
        }
    }

    /// Wait until every queued write is in the files (tests, app exit, explicit reloads).
    #[cfg(target_os = "macos")]
    pub fn flush_store(&self) {
        self.store.persist.wait_idle();
    }

    pub fn get_items(&self, key: &str, group: &str) -> crate::Result<Option<String>> {
        Ok(self.read_view(group)?.get(key).cloned())
    }

    pub fn reload_all_timelines(&self) -> crate::Result<bool> {
        // WidgetKit reads the files: they must hold every write made before this call.
        #[cfg(target_os = "macos")]
        self.flush_store();
        self.reload_all_timelines_now()
    }

    pub(crate) fn reload_all_timelines_now(&self) -> crate::Result<bool> {
        let _ = self.app.emit("widget-reload", "all");
        #[cfg(target_os = "macos")]
        if !unsafe { macos_widget_reload_all() } {
            return Err(Error::Unsupported(
                "WidgetKit reload needs macOS 11+".into(),
            ));
        }
        Ok(true)
    }

    pub fn reload_timelines(&self, of_kind: &str) -> crate::Result<bool> {
        #[cfg(target_os = "macos")]
        self.flush_store();
        let _ = self.app.emit("widget-reload", of_kind);
        #[cfg(target_os = "macos")]
        {
            let c = CString::new(of_kind)
                .map_err(|_| Error::new("reload_timelines: kind contains a NUL byte"))?;
            if !unsafe { macos_widget_reload_kind(c.as_ptr()) } {
                return Err(Error::Unsupported(
                    "WidgetKit reload needs macOS 11+".into(),
                ));
            }
        }
        Ok(true)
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

    /// Test seam: the next store access sweeps the sibling transports (as 30 s later).
    #[doc(hidden)]
    pub fn expire_sweeps(&self) {
        #[cfg(target_os = "macos")]
        self.store.sibling_sweeps.lock().unwrap().clear();
    }
}

// ---- port surface (ADR 0012 §2), with today's behaviour --------------------------------

#[allow(dead_code)] // called by the shared write core (`crate::write`, K5)
impl<R: Runtime> Widget<R> {
    /// Apply `delta` to `group`'s store in one read-modify-write; the transports written.
    pub(crate) fn write_delta(
        &self,
        group: &str,
        delta: store::Delta,
    ) -> crate::Result<Vec<String>> {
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

    /// Reload the native widgets of `scope`: today's two paths (all / one kind).
    pub(crate) fn reload(&self, scope: Reload) -> crate::Result<ReloadOutcome> {
        let r = match scope {
            Reload::All => self.reload_all_timelines(),
            Reload::Kind(kind) => self.reload_timelines(&kind),
        };
        Ok(match r {
            Ok(_) => ReloadOutcome::Ok,
            Err(e) => ReloadOutcome::Failed {
                error: e.to_string(),
            },
        })
    }
}
