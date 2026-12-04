//! Concrete Apple transports + path helpers.
//!
//! Every path comes from a [`StorePaths`] passed in (the plugin builds it once from the
//! environment, tests from their temp dirs): nothing here reads or writes process env.

use crate::error::Error;
use crate::models::WidgetConfig;
use crate::store::{
    self, config_key, encode_pending_actions, parse_pending_actions, touch_meta, DataMap,
    WidgetActionEnvelope, META_NONCE_KEY, META_UPDATED_AT_KEY, PENDING_ACTIONS_KEY,
};
use crate::transport::{
    Receipt, StorePaths, Transport, NAME_APPGROUP, NAME_CONTAINER, NAME_DEFAULTS,
};
use std::ffi::{CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Widget extension bundle id for the sandbox Containers path.
pub fn extension_bundle_id(paths: &StorePaths, group: &str) -> String {
    if let Some(b) = paths.extension_bundle.as_deref().filter(|b| !b.is_empty()) {
        return b.to_string();
    }
    let app_id = crate::group::app_group_suffix(group).unwrap_or(group);
    format!("{app_id}.widgetkit")
}

pub fn sandbox_widget_data_path(paths: &StorePaths, group: &str) -> PathBuf {
    // Callers that take `group` from IPC must pass `crate::group::validate_group` first.
    // Defense in depth: refuse path segments that would escape Containers.
    let segment = extension_bundle_id(paths, group);
    let safe = if segment.is_empty()
        || segment == "."
        || segment == ".."
        || segment.contains('/')
        || segment.contains('\\')
    {
        "_invalid_group".to_string()
    } else {
        segment
    };
    paths
        .container_root
        .join("Library/Containers")
        .join(safe)
        .join("Data")
        .join("widget_data.json")
}

pub fn sandbox_receipt_path(paths: &StorePaths, group: &str) -> PathBuf {
    sandbox_widget_data_path(paths, group).with_file_name("widget_receipt.json")
}

pub fn app_group_receipt_path(data_file: &Path) -> PathBuf {
    data_file.with_file_name("widget_receipt.json")
}

// ponytail: process-wide caches below never shrink; one entry per store file / group the
// app touches (a handful). Bound them if an app ever cycles through many groups.

/// Identity of a file version from `stat`: a rename (new inode) or rewrite (mtime, size)
/// changes it.
type FileStamp = (u64, i64, i64, u64);

fn file_stamp(meta: &fs::Metadata) -> FileStamp {
    use std::os::unix::fs::MetadataExt;
    (meta.len(), meta.mtime(), meta.mtime_nsec(), meta.ino())
}

/// Parsed store files by path, valid while their [`FileStamp`] is unchanged.
static READS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<PathBuf, (FileStamp, DataMap)>>,
> = std::sync::LazyLock::new(Default::default);

/// Read a store file, reusing the last parse while `stat` says the file is the same.
///
/// macOS checks every `open` / `rename` / directory listing inside a Group Container
/// with the container manager, and that check now and then stalls for 5 s (seen from
/// any process, signed or not). `stat` is not checked, so polling and read-before-write
/// cost a `stat` unless the extension really wrote something.
pub fn read_map_file(path: &Path) -> Option<DataMap> {
    let Ok(meta) = fs::metadata(path) else {
        READS.lock().unwrap().remove(path);
        return None;
    };
    let stamp = file_stamp(&meta);
    if let Some((s, m)) = READS.lock().unwrap().get(path) {
        if *s == stamp {
            return Some(m.clone());
        }
    }
    let map: DataMap = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    // Stamp taken before the read: a write racing the read gets a new stamp and is read
    // again next time, never cached under the old one.
    READS
        .lock()
        .unwrap()
        .insert(path.to_path_buf(), (stamp, map.clone()));
    Some(map)
}

/// After our own write: remember what we wrote under the stamp of the file we wrote, so
/// the next read needs no `open`. Not a `stat` of `path` after the rename: a racing
/// writer (another thread, the extension) may have renamed its file there meanwhile, and
/// our map would be served under its stamp until the file changes again.
fn remember_written(path: &Path, stamp: FileStamp, map: &DataMap) {
    READS
        .lock()
        .unwrap()
        .insert(path.to_path_buf(), (stamp, map.clone()));
}

fn unique_tmp_path(path: &Path) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    path.with_extension(format!("tmp.{}.{}", std::process::id(), nanos))
}

/// Write via a temp file + rename; returns the stamp of the file written (a rename keeps
/// its inode, size and mtime). `durable`: `F_FULLFSYNC` the temp file before the rename
/// (see [`StorePaths::skip_fsync`]).
fn write_bytes_atomic(path: &Path, bytes: &[u8], durable: bool) -> crate::Result<FileStamp> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| Error::Io(e.to_string()))?;
    }
    // Exclusive create_new — pid+nanos alone can collide under concurrent writers.
    let mut tmp = unique_tmp_path(path);
    let mut file = loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(f) => break f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                tmp = unique_tmp_path(path);
                continue;
            }
            Err(e) => return Err(Error::Io(e.to_string())),
        }
    };
    let stamp = match file
        .write_all(bytes)
        .and_then(|_| if durable { file.sync_all() } else { Ok(()) })
        .and_then(|_| file.metadata())
    {
        Ok(meta) => file_stamp(&meta),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(Error::Io(e.to_string()));
        }
    };
    drop(file);
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        Error::Io(e.to_string())
    })?;
    Ok(stamp)
}

pub fn write_map_file(path: &Path, map: &DataMap) -> crate::Result<()> {
    write_map_file_with(path, map, true)
}

fn write_map_file_with(path: &Path, map: &DataMap, durable: bool) -> crate::Result<()> {
    let json = serde_json::to_string_pretty(map).map_err(|e| Error::new(e.to_string()))?;
    let stamp = write_bytes_atomic(path, json.as_bytes(), durable)?;
    remember_written(path, stamp, map);
    Ok(())
}

fn read_receipt_file(path: &Path) -> Option<Receipt> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn write_receipt_file(path: &Path, receipt: &Receipt, durable: bool) -> crate::Result<()> {
    let json = serde_json::to_string(receipt).map_err(|e| Error::new(e.to_string()))?;
    write_bytes_atomic(path, json.as_bytes(), durable).map(drop)
}

pub fn write_sandbox_map(paths: &StorePaths, group: &str, map: &DataMap) -> crate::Result<()> {
    write_map_file_with(
        &sandbox_widget_data_path(paths, group),
        map,
        !paths.skip_fsync,
    )
}

extern "C" {
    fn macos_widget_container_path(group: *const std::ffi::c_char) -> *mut std::ffi::c_char;
    fn macos_widget_free_string(ptr: *mut std::ffi::c_char);
    fn macos_widget_set_defaults_map(
        group: *const std::ffi::c_char,
        json_map: *const std::ffi::c_char,
    ) -> bool;
    fn macos_widget_get_defaults_map(group: *const std::ffi::c_char) -> *mut std::ffi::c_char;
    fn macos_widget_set_defaults_string(
        group: *const std::ffi::c_char,
        key: *const std::ffi::c_char,
        value: *const std::ffi::c_char,
    ) -> bool;
    fn macos_widget_get_defaults_string(
        group: *const std::ffi::c_char,
        key: *const std::ffi::c_char,
    ) -> *mut std::ffi::c_char;
}

/// App Group container per group: resolved once (the lookup is an XPC call to the
/// container manager, which can stall like the file checks).
pub(crate) fn shared_container_dir(group: &str) -> Option<PathBuf> {
    static DIRS: std::sync::LazyLock<
        std::sync::Mutex<std::collections::HashMap<String, Option<PathBuf>>>,
    > = std::sync::LazyLock::new(Default::default);
    if let Some(d) = DIRS.lock().unwrap().get(group) {
        return d.clone();
    }
    let dir = lookup_container_dir(group);
    DIRS.lock().unwrap().insert(group.to_string(), dir.clone());
    dir
}

fn lookup_container_dir(group: &str) -> Option<PathBuf> {
    let c_group = CString::new(group).ok()?;
    let ptr = unsafe { macos_widget_container_path(c_group.as_ptr()) };
    if ptr.is_null() {
        return None;
    }
    let path = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { macos_widget_free_string(ptr) };
    Some(PathBuf::from(path))
}

fn resolve_app_group_data_file(paths: &StorePaths, group: &str) -> Option<PathBuf> {
    paths
        .app_group_file
        .clone()
        .or_else(|| shared_container_dir(group).map(|d| d.join("widget_data.json")))
}

/// The lock file both sides take around a store change (ADR 0011 I1):
/// `widget_data.json.lock` next to the App Group file, else (no App Group container:
/// ad-hoc `widgetContainer` builds) next to the extension's container file, which both
/// sides compute from the same paths.
pub fn store_lock_path(paths: &StorePaths, group: &str) -> PathBuf {
    let data = resolve_app_group_data_file(paths, group)
        .unwrap_or_else(|| sandbox_widget_data_path(paths, group));
    PathBuf::from(format!("{}.lock", data.display()))
}

/// The image store folder (ADR 0008 §3): `widget-images/` next to the same data file as
/// [`store_lock_path`], which the extension finds by the same rule.
pub fn images_dir(paths: &StorePaths, group: &str) -> PathBuf {
    resolve_app_group_data_file(paths, group)
        .unwrap_or_else(|| sandbox_widget_data_path(paths, group))
        .with_file_name(crate::images::DIR_NAME)
}

/// Run `f` holding an exclusive `flock` on [`store_lock_path`] — the lock the widget
/// extension takes around its store changes, so a tap is never wiped by a host write or
/// drained twice. Re-entrant per thread (BSD `flock` on a second descriptor of the same
/// file would block on ourselves). `f` runs unlocked only if the lock file cannot be
/// opened.
pub fn with_store_lock<T>(paths: &StorePaths, group: &str, f: impl FnOnce() -> T) -> T {
    use std::cell::Cell;
    use std::os::fd::AsRawFd;
    extern "C" {
        fn flock(fd: std::ffi::c_int, operation: std::ffi::c_int) -> std::ffi::c_int;
    }
    const LOCK_EX: std::ffi::c_int = 2;
    thread_local!(static DEPTH: Cell<u32> = const { Cell::new(0) });

    if DEPTH.with(Cell::get) > 0 {
        return f();
    }
    // One descriptor per lock file for the process: opening it again would be another
    // container check (see `read_map_file`). The mutex keeps our own threads apart
    // (`flock` on one shared descriptor does not); `flock` keeps the extension out.
    static LOCKS: std::sync::LazyLock<
        std::sync::Mutex<std::collections::HashMap<PathBuf, Arc<std::sync::Mutex<fs::File>>>>,
    > = std::sync::LazyLock::new(Default::default);
    const LOCK_UN: std::ffi::c_int = 8;
    let lock = store_lock_path(paths, group);
    let cached = LOCKS.lock().unwrap().get(&lock).cloned();
    let file = match cached {
        Some(f) => f,
        None => {
            if let Some(dir) = lock.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let Ok(opened) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&lock)
            else {
                return f();
            };
            let shared = Arc::new(std::sync::Mutex::new(opened));
            LOCKS.lock().unwrap().entry(lock).or_insert(shared).clone()
        }
    };
    let held = file.lock().unwrap_or_else(|e| e.into_inner());
    unsafe { flock(held.as_raw_fd(), LOCK_EX) };
    DEPTH.with(|d| d.set(d.get() + 1));
    let out = f();
    DEPTH.with(|d| d.set(d.get() - 1));
    unsafe { flock(held.as_raw_fd(), LOCK_UN) };
    drop(held);
    out
}

// ─── Transports ───────────────────────────────────────────────────────────────

struct FileTransport {
    name: &'static str,
    data_path: PathBuf,
    receipt_path: PathBuf,
    /// Local availability: parent exists or can be created / override set.
    available: bool,
    /// `F_FULLFSYNC` each write (see [`StorePaths::skip_fsync`]).
    durable: bool,
}

impl Transport for FileTransport {
    fn name(&self) -> &'static str {
        self.name
    }

    fn available(&self) -> bool {
        self.available
    }

    fn read(&self) -> Option<DataMap> {
        read_map_file(&self.data_path)
    }

    fn write(&self, map: &DataMap) -> crate::Result<()> {
        write_map_file_with(&self.data_path, map, self.durable)
    }

    fn read_receipt(&self) -> Option<Receipt> {
        read_receipt_file(&self.receipt_path)
    }

    fn write_receipt(&self, receipt: &Receipt) -> crate::Result<()> {
        write_receipt_file(&self.receipt_path, receipt, self.durable)
    }
}

struct UserDefaultsTransport {
    group: String,
}

impl Transport for UserDefaultsTransport {
    fn name(&self) -> &'static str {
        NAME_DEFAULTS
    }

    fn available(&self) -> bool {
        // Suite construction usually succeeds even when delivery won't — local only.
        CString::new(self.group.as_str()).is_ok()
    }

    fn read(&self) -> Option<DataMap> {
        let c_group = CString::new(self.group.as_str()).ok()?;
        let ptr = unsafe { macos_widget_get_defaults_map(c_group.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let json = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { macos_widget_free_string(ptr) };
        serde_json::from_str(&json).ok()
    }

    fn write(&self, map: &DataMap) -> crate::Result<()> {
        let compact = serde_json::to_string(map).map_err(|e| Error::new(e.to_string()))?;
        let c_group = CString::new(self.group.as_str()).map_err(|e| Error::new(e.to_string()))?;
        let c_json = CString::new(compact).map_err(|e| Error::new(e.to_string()))?;
        let ok = unsafe { macos_widget_set_defaults_map(c_group.as_ptr(), c_json.as_ptr()) };
        if ok {
            Ok(())
        } else {
            Err(Error::new("UserDefaults map write failed"))
        }
    }

    fn read_receipt(&self) -> Option<Receipt> {
        let c_group = CString::new(self.group.as_str()).ok()?;
        let c_key = CString::new("widget_receipt").ok()?;
        let ptr = unsafe { macos_widget_get_defaults_string(c_group.as_ptr(), c_key.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let json = unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { macos_widget_free_string(ptr) };
        serde_json::from_str(&json).ok()
    }

    fn write_receipt(&self, receipt: &Receipt) -> crate::Result<()> {
        let json = serde_json::to_string(receipt).map_err(|e| Error::new(e.to_string()))?;
        let c_group = CString::new(self.group.as_str()).map_err(|e| Error::new(e.to_string()))?;
        let c_key = CString::new("widget_receipt").map_err(|e| Error::new(e.to_string()))?;
        let c_val = CString::new(json).map_err(|e| Error::new(e.to_string()))?;
        let ok = unsafe {
            macos_widget_set_defaults_string(c_group.as_ptr(), c_key.as_ptr(), c_val.as_ptr())
        };
        if ok {
            Ok(())
        } else {
            Err(Error::new("UserDefaults receipt write failed"))
        }
    }
}

/// App Group shared-container file transport.
///
/// Fails loud when the OS does not return a container URL (typical for ad-hoc
/// signing). Set `transport = "widgetContainer"` for local ad-hoc builds, or
/// [`StorePaths::app_group_file`] in tests.
pub fn app_group_transport(paths: &StorePaths, group: &str) -> crate::Result<Arc<dyn Transport>> {
    let path = resolve_app_group_data_file(paths, group).ok_or_else(|| {
        Error::new(format!(
            "App Group '{group}' is unavailable (containerURL returned nil).\n\
             • Enable App Groups on App + Widget Extension targets\n\
             • Sign with a real Team ID — ad-hoc does not share the App Group container\n\
             • For local/ad-hoc development set plugins.widgets.transport = \"widgetContainer\"\n\
             • Tests may set WIDGET_APP_GROUP_DATA_FILE to a writable path"
        ))
    })?;
    let receipt = app_group_receipt_path(&path);
    Ok(Arc::new(FileTransport {
        name: NAME_APPGROUP,
        data_path: path,
        receipt_path: receipt,
        available: true,
        durable: !paths.skip_fsync,
    }))
}

/// App Group UserDefaults suite transport (same Team ID requirements as App Group file).
/// [`StorePaths::defaults_file`] stands in for the suite when set.
pub fn user_defaults_transport(paths: &StorePaths, group: &str) -> Arc<dyn Transport> {
    if let Some(file) = &paths.defaults_file {
        return Arc::new(FileTransport {
            name: NAME_DEFAULTS,
            receipt_path: app_group_receipt_path(file),
            data_path: file.clone(),
            available: true,
            durable: !paths.skip_fsync,
        });
    }
    Arc::new(UserDefaultsTransport {
        group: group.to_string(),
    })
}

/// Widget extension sandbox container file (ad-hoc friendly; host must not be sandboxed).
pub fn widget_container_transport(paths: &StorePaths, group: &str) -> Arc<dyn Transport> {
    let sandbox = sandbox_widget_data_path(paths, group);
    Arc::new(FileTransport {
        name: NAME_CONTAINER,
        receipt_path: sandbox_receipt_path(paths, group),
        available: true,
        data_path: sandbox,
        durable: !paths.skip_fsync,
    })
}

/// All host-writable Apple transports for `group` (best-effort App Group).
pub fn all_transports(paths: &StorePaths, group: &str) -> Vec<Arc<dyn Transport>> {
    let mut out = Vec::new();
    match app_group_transport(paths, group) {
        Ok(t) => out.push(t),
        Err(e) => log::debug!("all_transports: appGroup skipped: {e}"),
    }
    out.push(user_defaults_transport(paths, group));
    out.push(widget_container_transport(paths, group));
    out
}

/// Wipe leftover maps on every Apple transport **except** `keep` (best-effort).
///
/// Writes an empty map with **no** meta bump so a cleared sibling cannot win
/// `pick_freshest` by nonce. The configured driver is never wiped here — a
/// failed follow-up write must not erase the last good primary map.
///
/// Each wipe is `read → merge pending into `into` → write empty → re-read`.
/// A nonempty re-read always folds pending again and retries — never a final
/// blind empty write that could clobber a tap that arrived after the re-read.
pub fn clear_sibling_transports(paths: &StorePaths, group: &str, keep: &str, into: &mut DataMap) {
    for t in all_transports(paths, group) {
        if t.name() == keep || !t.available() {
            continue;
        }
        for _ in 0..5 {
            let Some(existing) = t.read() else { break };
            if existing.is_empty() {
                break;
            }
            merge_pending_from_map(into, &existing);
            if let Err(e) = t.write(&DataMap::new()) {
                log::debug!("clear_sibling_transports({}): {e}", t.name());
                break;
            }
            match t.read() {
                None => break,
                Some(after) if after.is_empty() => break,
                Some(after) => {
                    // Something reappeared (likely a tap) — fold in and retry wipe.
                    merge_pending_from_map(into, &after);
                }
            }
        }
        // Attempts exhausted: preserve any residual pending in `into`, do not
        // blind-wipe (that race is what drops taps).
        if let Some(left) = t.read() {
            if !left.is_empty() {
                merge_pending_from_map(into, &left);
            }
        }
    }
}

fn pending_action_key(a: &crate::store::WidgetActionEnvelope) -> String {
    // Structured JSON — `|` in action/payload must not collide envelopes.
    serde_json::to_string(&(&a.action, &a.widget_id, &a.payload, a.ts))
        .unwrap_or_else(|_| format!("{}:{}:{:?}", a.action, a.widget_id, a.ts))
}

fn merge_pending_from_map(into: &mut DataMap, src: &DataMap) {
    use crate::store::{encode_pending_actions, parse_pending_actions, PENDING_ACTIONS_KEY};
    let incoming = parse_pending_actions(src.get(PENDING_ACTIONS_KEY).map(|s| s.as_str()));
    if incoming.is_empty() {
        return;
    }
    let mut merged = parse_pending_actions(into.get(PENDING_ACTIONS_KEY).map(|s| s.as_str()));
    let mut seen: std::collections::HashSet<String> =
        merged.iter().map(pending_action_key).collect();
    for a in incoming {
        if seen.insert(pending_action_key(&a)) {
            merged.push(a);
        }
    }
    match encode_pending_actions(&merged) {
        Ok(s) => {
            into.insert(PENDING_ACTIONS_KEY.into(), s);
        }
        Err(e) => log::debug!("merge_pending_from_map encode: {e}"),
    }
}

/// Fold `pending_actions` from every readable transport into `map` (deduped).
///
/// Used by host writes before [`clear_sibling_transports`].
pub fn merge_pending_into_map(paths: &StorePaths, map: &mut DataMap, group: &str) {
    merge_pending_in(map, &all_transports(paths, group));
}

/// [`merge_pending_into_map`] over the given transports only.
pub fn merge_pending_in(map: &mut DataMap, transports: &[Arc<dyn Transport>]) {
    for t in transports {
        if !t.available() {
            continue;
        }
        if let Some(m) = t.read() {
            merge_pending_from_map(map, &m);
        }
    }
}

/// Max `__meta_nonce__` across every readable sibling transport.
pub fn max_nonce_across(paths: &StorePaths, group: &str) -> u64 {
    max_nonce_in(&all_transports(paths, group))
}

/// [`max_nonce_across`] over the given transports only.
pub fn max_nonce_in(transports: &[Arc<dyn Transport>]) -> u64 {
    transports
        .iter()
        .filter_map(|t| t.read())
        .map(|m| store::map_nonce(&m))
        .max()
        .unwrap_or(0)
}

/// Collect `pending_actions` from every readable sibling (including primary).
///
/// Call on poll — siblings may still hold taps after a driver latch; config
/// writes clear leftover maps via [`clear_sibling_transports`] instead.
pub fn harvest_pending_actions(
    paths: &StorePaths,
    group: &str,
) -> Vec<crate::store::WidgetActionEnvelope> {
    harvest_pending_in(&all_transports(paths, group))
}

/// [`harvest_pending_actions`] over the given transports only.
pub fn harvest_pending_in(
    transports: &[Arc<dyn Transport>],
) -> Vec<crate::store::WidgetActionEnvelope> {
    use crate::store::{parse_pending_actions, PENDING_ACTIONS_KEY};
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for t in transports {
        if !t.available() {
            continue;
        }
        let Some(m) = t.read() else { continue };
        for a in parse_pending_actions(m.get(PENDING_ACTIONS_KEY).map(|s| s.as_str())) {
            if seen.insert(pending_action_key(&a)) {
                out.push(a);
            }
        }
    }
    out.sort_by_key(|a| a.ts);
    out
}

/// Clear drained `pending_actions` on every transport after a successful host drain.
///
/// Re-reads each transport and keeps any actions that arrived after `drained` was
/// harvested (matched by action|widget|payload|ts with multiplicity), so a tap
/// between harvest and clear is not lost.
pub fn clear_pending_actions_everywhere(
    paths: &StorePaths,
    group: &str,
    drained: &[crate::store::WidgetActionEnvelope],
) {
    clear_pending_actions_in(&all_transports(paths, group), drained);
}

/// [`clear_pending_actions_everywhere`] over the given transports only.
pub fn clear_pending_actions_in(
    transports: &[Arc<dyn Transport>],
    drained: &[crate::store::WidgetActionEnvelope],
) {
    use crate::store::{
        encode_pending_actions, map_nonce, parse_pending_actions, PENDING_ACTIONS_KEY,
    };
    use std::collections::HashMap;

    fn filter_pending(
        current: Vec<crate::store::WidgetActionEnvelope>,
        drained_counts: &HashMap<String, usize>,
    ) -> Vec<crate::store::WidgetActionEnvelope> {
        let mut counts = drained_counts.clone();
        current
            .into_iter()
            .filter(|a| {
                let key = pending_action_key(a);
                if let Some(c) = counts.get_mut(&key) {
                    if *c > 0 {
                        *c -= 1;
                        return false;
                    }
                }
                true
            })
            .collect()
    }

    let mut drained_counts: HashMap<String, usize> = HashMap::new();
    for a in drained {
        *drained_counts.entry(pending_action_key(a)).or_default() += 1;
    }

    for t in transports {
        if !t.available() {
            continue;
        }
        for attempt in 0..5 {
            let Some(m_at_read) = t.read() else {
                break;
            };
            let nonce_at_read = map_nonce(&m_at_read);
            let pending_snapshot = m_at_read.get(PENDING_ACTIONS_KEY).cloned();
            let current = parse_pending_actions(pending_snapshot.as_deref());
            if current.is_empty() {
                break;
            }

            let Some(m_disk) = t.read() else {
                break;
            };
            let disk_nonce = map_nonce(&m_disk);
            let disk_pending = m_disk.get(PENDING_ACTIONS_KEY).cloned();
            if (disk_nonce > nonce_at_read || disk_pending != pending_snapshot) && attempt + 1 < 5 {
                continue;
            }

            let fresh = parse_pending_actions(m_disk.get(PENDING_ACTIONS_KEY).map(|s| s.as_str()));
            if fresh.is_empty() {
                break;
            }
            let remaining = filter_pending(fresh, &drained_counts);
            let encoded = match encode_pending_actions(&remaining) {
                Ok(s) => s,
                Err(e) => {
                    log::debug!("clear_pending_actions_everywhere encode({}): {e}", t.name());
                    break;
                }
            };
            let mut m = m_disk;
            m.insert(PENDING_ACTIONS_KEY.into(), encoded);
            // Do NOT touch_meta here — bumping nonce on a probe-only sibling lets it
            // win pick_freshest and wipe the live config on the next host poll.
            if let Err(e) = t.write(&m) {
                log::debug!("clear_pending_actions_everywhere({}): {e}", t.name());
            }
            break;
        }
    }
}

// ─── Helpers used by integration tests ────────────────────────────────────────

/// Maps on the file transports: the sandbox container, then the App Group file.
pub fn read_file_transports(paths: &StorePaths, group: &str) -> Vec<DataMap> {
    let mut maps = Vec::new();
    if let Some(m) = read_map_file(&sandbox_widget_data_path(paths, group)) {
        maps.push(m);
    }
    if let Some(m) = paths.app_group_file.as_deref().and_then(read_map_file) {
        maps.push(m);
    }
    maps
}

pub fn get_config_freshest(
    paths: &StorePaths,
    group: &str,
    widget_id: &str,
    extra: impl IntoIterator<Item = DataMap>,
) -> crate::Result<Option<WidgetConfig>> {
    let mut maps = read_file_transports(paths, group);
    maps.extend(extra);
    let freshest = store::pick_freshest(maps);
    let Some(raw) = freshest.get(&config_key(widget_id)) else {
        return Ok(None);
    };
    let config: WidgetConfig =
        serde_json::from_str(raw).map_err(|e| Error::new(format!("parse config: {e}")))?;
    Ok(Some(config))
}

pub fn put_config_in_map(
    map: &mut DataMap,
    widget_id: &str,
    config: &WidgetConfig,
) -> crate::Result<()> {
    let json = serde_json::to_string(config).map_err(|e| Error::new(e.to_string()))?;
    map.insert(config_key(widget_id), json);
    touch_meta(map);
    Ok(())
}

pub fn enqueue_action_like_extension(
    paths: &StorePaths,
    action: &str,
    payload: Option<&str>,
    widget_id: &str,
    group: &str,
) -> crate::Result<()> {
    let path = sandbox_widget_data_path(paths, group);
    let mut map = read_map_file(&path).unwrap_or_default();
    let mut actions = parse_pending_actions(map.get(PENDING_ACTIONS_KEY).map(|s| s.as_str()));
    actions.push(WidgetActionEnvelope::new(
        action,
        payload.map(|s| s.to_string()),
        widget_id,
        group,
    ));
    map.insert(
        PENDING_ACTIONS_KEY.into(),
        encode_pending_actions(&actions)?,
    );
    touch_meta(&mut map);
    write_sandbox_map(paths, group, &map)
}

pub fn poll_pending_actions_files(
    paths: &StorePaths,
    group: &str,
) -> crate::Result<Vec<WidgetActionEnvelope>> {
    let maps = read_file_transports(paths, group);
    let mut freshest = store::pick_freshest(maps);
    let actions = parse_pending_actions(freshest.get(PENDING_ACTIONS_KEY).map(|s| s.as_str()));
    if actions.is_empty() {
        return Ok(Vec::new());
    }
    freshest.insert(PENDING_ACTIONS_KEY.into(), "[]".into());
    touch_meta(&mut freshest);
    write_sandbox_map(paths, group, &freshest)?;
    if let Some(p) = &paths.app_group_file {
        let _ = write_map_file_with(p, &freshest, !paths.skip_fsync);
    }
    Ok(actions)
}

pub fn map_with_nonce(
    nonce: u64,
    widget_id: &str,
    config: &WidgetConfig,
) -> crate::Result<DataMap> {
    let mut map = DataMap::new();
    put_config_in_map(&mut map, widget_id, config)?;
    map.insert(META_NONCE_KEY.into(), nonce.to_string());
    map.insert(META_UPDATED_AT_KEY.into(), store::now_ms().to_string());
    Ok(map)
}
