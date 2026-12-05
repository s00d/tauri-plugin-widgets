//! Model-based test of the shared store (ADR 0011 I1–I4): the app host (IPC and the Rust
//! API) and a second writer playing the widget extension (macOS: WidgetKit extension on
//! the App Group / container files under their `flock`; Windows: the Widgets Board
//! provider on `widget_data.json` under its `.lock`) change one store in random order.
//! The extension follows its own algorithm: lock → freshest map by nonce → change →
//! `nonce = max + 1` → write every transport. Checked after every step against a
//! `BTreeMap` + tap queue: no key or tap lost or duplicated, the nonce only grows.
//! Plus one threaded story (barrier, exact count). `PROPTEST_CASES` overrides the count.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::collections::BTreeMap;
use std::sync::{Arc, Barrier};

use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use tauri_plugin_widgets::store::{
    apply_state_patch, map_nonce, map_updated_at, parse_pending_actions, DataMap,
    WidgetActionEnvelope, META_NONCE_KEY, META_UPDATED_AT_KEY, PENDING_ACTIONS_KEY,
};

use crate::common::island::{Clock, ACTION_TICK};
use crate::common::*;

/// Keys only the host writes, keys only the extension writes, one counter both change.
const HOST_KEYS: [&str; 2] = ["h0", "h1"];
const EXT_KEYS: [&str; 2] = ["e0", "e1"];
const COUNTER: &str = "state:counter";

/// The freshest map by `(nonce, updatedAt)`, as the extension picks it.
pub fn freshest(maps: impl IntoIterator<Item = DataMap>) -> DataMap {
    maps.into_iter()
        .max_by_key(|m| (map_nonce(m), map_updated_at(m)))
        .unwrap_or_default()
}

/// `{"n": k}` of a stored counter layer (0 when missing).
fn counter_of(raw: Option<&str>) -> i64 {
    raw.and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v["n"].as_i64())
        .unwrap_or(0)
}

/// The counter layer after one `{"n": "$inc"}` patch, as both sides apply it.
fn inc_layer(raw: Option<&str>) -> String {
    let mut layer = raw
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let current = layer.clone();
    let patch = json!({"n": "$inc"});
    apply_state_patch(&mut layer, &current, patch.as_object().unwrap());
    Value::Object(layer).to_string()
}

/// The widget extension / Board provider, writing the store files the way the native
/// code does (not through the host's code paths).
pub struct Ext {
    ts: std::sync::atomic::AtomicU64,
    #[cfg(target_os = "macos")]
    paths: tauri_plugin_widgets::transport::StorePaths,
}

impl Ext {
    /// The extension of the sandboxed test app (same paths the plugin resolves).
    pub fn new() -> Self {
        sandbox();
        Self {
            ts: 1.into(),
            #[cfg(target_os = "macos")]
            paths: store_paths(),
        }
    }

    /// Queue a tap with payload `payload` (unique per case, increasing `ts`).
    pub fn tap(&self, payload: &str) {
        let ts = self.ts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.rmw(|m| {
            let mut q = parse_pending_actions(m.get(PENDING_ACTIONS_KEY).map(String::as_str));
            q.push(WidgetActionEnvelope {
                action: "tap".into(),
                payload: Some(payload.into()),
                ts,
                widget_id: "w".into(),
                group: DEFAULT_GROUP.into(),
                instance: None,
            });
            m.insert(
                PENDING_ACTIONS_KEY.into(),
                serde_json::to_string(&q).unwrap(),
            );
        });
    }

    pub fn set(&self, key: &str, value: &str) {
        self.rmw(|m| {
            m.insert(key.into(), value.into());
        });
    }

    pub fn inc(&self, key: &str) {
        self.rmw(|m| {
            let next = inc_layer(m.get(key).map(String::as_str));
            m.insert(key.into(), next);
        });
    }

    /// The store as the extension reads it right now.
    pub fn read(&self) -> DataMap {
        freshest(self.maps())
    }

    #[cfg(target_os = "macos")]
    fn transports(&self) -> Vec<std::sync::Arc<dyn tauri_plugin_widgets::Transport>> {
        tauri_plugin_widgets::macos_transport::all_transports(&self.paths, DEFAULT_GROUP)
    }

    #[cfg(target_os = "macos")]
    fn maps(&self) -> Vec<DataMap> {
        self.transports().iter().filter_map(|t| t.read()).collect()
    }

    /// Empty every transport (the UserDefaults suite outlives the sandbox).
    #[cfg(target_os = "macos")]
    pub fn reset(&self) {
        for t in self.transports() {
            let _ = t.write(&DataMap::new());
        }
    }

    /// The App Group / container file the host works on (the test app's driver).
    #[cfg(target_os = "macos")]
    pub fn driver_file(&self) -> std::path::PathBuf {
        tauri_plugin_widgets::macos_transport::sandbox_widget_data_path(&self.paths, DEFAULT_GROUP)
    }

    /// Lock → freshest → change → `nonce = max + 1` → every transport (WidgetDataStore).
    #[cfg(target_os = "macos")]
    fn rmw(&self, f: impl FnOnce(&mut DataMap)) {
        tauri_plugin_widgets::macos_transport::with_store_lock(&self.paths, DEFAULT_GROUP, || {
            let ts = self.transports();
            let maps: Vec<DataMap> = ts.iter().filter_map(|t| t.read()).collect();
            let top = maps.iter().map(map_nonce).max().unwrap_or(0);
            let mut m = freshest(maps);
            f(&mut m);
            m.insert(META_NONCE_KEY.into(), (top + 1).to_string());
            m.insert(META_UPDATED_AT_KEY.into(), now().to_string());
            for t in &ts {
                t.write(&m).unwrap();
            }
        });
    }

    #[cfg(target_os = "windows")]
    pub fn driver_file(&self) -> std::path::PathBuf {
        sandbox().join("win/widget_data.json")
    }

    #[cfg(target_os = "windows")]
    pub fn reset(&self) {}

    #[cfg(target_os = "windows")]
    fn maps(&self) -> Vec<DataMap> {
        std::fs::read_to_string(self.driver_file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .into_iter()
            .collect()
    }

    /// Store.cs `WithFileLock`: exclusive `.lock` (no sharing), read, change, nonce + 1,
    /// temp file + move.
    #[cfg(target_os = "windows")]
    fn rmw(&self, f: impl FnOnce(&mut DataMap)) {
        use std::os::windows::fs::OpenOptionsExt;
        let path = self.driver_file();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let lock = std::path::PathBuf::from(format!("{}.lock", path.display()));
        let _held = loop {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(0)
                .open(&lock)
            {
                Ok(f) => break f,
                // The host holds it for one read-modify-write.
                Err(e) if e.raw_os_error() == Some(32) => std::thread::yield_now(),
                Err(e) => panic!("{e}"),
            }
        };
        let mut m = freshest(self.maps());
        let top = map_nonce(&m);
        f(&mut m);
        m.insert(META_NONCE_KEY.into(), (top + 1).to_string());
        m.insert(META_UPDATED_AT_KEY.into(), now().to_string());
        let tmp = path.with_extension("ext.tmp");
        std::fs::write(&tmp, serde_json::to_string(&m).unwrap()).unwrap();
        std::fs::rename(&tmp, &path).unwrap();
    }

    /// An old provider's `File.Copy` caught half way: the file holds a prefix of the map.
    pub fn tear(&self) -> String {
        let path = self.driver_file();
        let full = std::fs::read_to_string(&path).unwrap_or_else(|_| "{}".into());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &full[..full.len() / 2]).unwrap();
        full
    }

    /// ... and done: the whole map lands.
    pub fn finish_tear(&self, full: &str) {
        std::fs::write(self.driver_file(), full).unwrap();
    }
}

fn now() -> u64 {
    tauri_plugin_widgets::store::now_ms()
}

// ---- actions --------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Action {
    /// `set_items` over IPC (macOS: queued, then flushed).
    HostSet(usize, u8),
    /// macOS: the host's `set_items` is still queued when the extension writes (the test
    /// holds the store lock, so the writer thread waits), then the queue flushes.
    HostSetRacing {
        host: (usize, u8),
        ext: (usize, u8),
    },
    /// `Widget::update_items` with `{"n": "$inc"}` on the counter.
    HostInc,
    ExtSet(usize, u8),
    ExtInc,
    ExtTap,
    /// `poll_pending_actions` over IPC.
    Drain,
    /// 30 s later: the next access sweeps the sibling transports; then a drain.
    SweepDrain,
    /// The host reads while the provider's write is half done; then it finishes.
    TornRead,
    /// The app quits and starts again over the same store.
    Restart,
}

fn action() -> impl Strategy<Value = Action> {
    let racing = if cfg!(target_os = "macos") { 2 } else { 0 };
    prop_oneof![
        3 => (0..2usize, any::<u8>()).prop_map(|(k, v)| Action::HostSet(k, v)),
        racing => (0..2usize, any::<u8>(), 0..2usize, any::<u8>())
            .prop_map(|(a, b, c, d)| Action::HostSetRacing { host: (a, b), ext: (c, d) }),
        2 => Just(Action::HostInc),
        3 => (0..2usize, any::<u8>()).prop_map(|(k, v)| Action::ExtSet(k, v)),
        2 => Just(Action::ExtInc),
        3 => Just(Action::ExtTap),
        2 => Just(Action::Drain),
        1 => Just(Action::SweepDrain),
        1 => Just(Action::TornRead),
        1 => Just(Action::Restart),
    ]
}

// ---- model ----------------------------------------------------------------------------

#[derive(Default, Debug)]
struct Model {
    keys: BTreeMap<String, String>,
    counter: i64,
    queue: Vec<String>,
    taps: u32,
}

struct Case {
    app: Option<App>,
    clock: Option<Arc<Clock>>,
    ext: Ext,
    model: Model,
    nonce: u64,
}

impl Case {
    fn start() -> Self {
        let ext = Ext::new();
        let app = App::clean();
        ext.reset();
        let mut case = Self {
            app: None,
            clock: None,
            ext,
            model: Model::default(),
            nonce: 0,
        };
        case.attach(app);
        case
    }

    /// The action poller parks on a test clock: it only runs when a test moves time, so
    /// the IPC drains here are the only consumers.
    fn attach(&mut self, app: App) {
        let clock = Clock::install(&app);
        clock.wait_park(0, ACTION_TICK);
        self.clock = Some(clock);
        self.app = Some(app);
    }

    fn app(&self) -> &App {
        self.app.as_ref().unwrap()
    }

    fn flush(&self) {
        #[cfg(target_os = "macos")]
        self.app().widget().flush_store();
    }

    fn drain(&mut self) -> Result<(), String> {
        let got = self.app().ok("poll_pending_actions", json!({}));
        let got: Vec<String> = got
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["payload"].as_str().unwrap_or_default().to_string())
            .collect();
        let want = std::mem::take(&mut self.model.queue);
        if got != want {
            return Err(format!("drain returned {got:?}, queued {want:?}"));
        }
        Ok(())
    }

    fn step(&mut self, a: &Action) -> Result<(), String> {
        match a {
            Action::HostSet(k, v) => {
                let (k, v) = (HOST_KEYS[*k], v.to_string());
                self.app().ok("set_items", json!({"key": k, "value": v}));
                self.model.keys.insert(k.into(), v);
                self.flush();
            }
            Action::HostSetRacing { host, ext } => {
                #[cfg(target_os = "macos")]
                {
                    let (hk, hv) = (HOST_KEYS[host.0], host.1.to_string());
                    let (ek, ev) = (EXT_KEYS[ext.0], ext.1.to_string());
                    tauri_plugin_widgets::macos_transport::with_store_lock(
                        &self.ext.paths,
                        DEFAULT_GROUP,
                        || {
                            self.app().ok("set_items", json!({"key": hk, "value": hv}));
                            self.ext.set(ek, &ev);
                        },
                    );
                    self.model.keys.insert(hk.into(), hv);
                    self.model.keys.insert(ek.into(), ev);
                    self.flush();
                }
                #[cfg(not(target_os = "macos"))]
                let _ = (host, ext);
            }
            Action::HostInc => {
                self.app()
                    .widget()
                    .update_items(DEFAULT_GROUP, |map| {
                        vec![(
                            COUNTER.into(),
                            Some(inc_layer(map.get(COUNTER).map(String::as_str))),
                        )]
                    })
                    .map_err(|e| e.to_string())?;
                self.model.counter += 1;
            }
            Action::ExtSet(k, v) => {
                let (k, v) = (EXT_KEYS[*k], v.to_string());
                self.ext.set(k, &v);
                self.model.keys.insert(k.into(), v);
            }
            Action::ExtInc => {
                self.ext.inc(COUNTER);
                self.model.counter += 1;
            }
            Action::ExtTap => {
                self.model.taps += 1;
                let p = format!("t{}", self.model.taps);
                self.ext.tap(&p);
                self.model.queue.push(p);
            }
            Action::Drain => self.drain()?,
            Action::SweepDrain => {
                tauri_plugin_widgets::test_support::store::expire_sweeps(self.app().app.handle());
                self.drain()?;
            }
            Action::TornRead => {
                let full = self.ext.tear();
                // Whatever it answers now, it must not keep it.
                let _ = self.app().call("get_items", json!({"key": HOST_KEYS[0]}));
                let _ = self.app().call("get_items", json!({"key": EXT_KEYS[0]}));
                self.ext.finish_tear(&full);
            }
            Action::Restart => {
                let app = self.app.take().unwrap().restart();
                self.attach(app);
            }
        }
        self.check()
    }

    /// Host reads, the extension's view and the nonce agree with the model.
    fn check(&mut self) -> Result<(), String> {
        let m = &self.model;
        for k in HOST_KEYS.iter().chain(&EXT_KEYS) {
            let got = self.app().ok("get_items", json!({"key": k}));
            let want = m.keys.get(*k).map_or(Value::Null, |v| json!(v));
            if got != want {
                return Err(format!("host reads {k} = {got}, model {want}"));
            }
        }
        let got = self.app().ok("get_items", json!({"key": COUNTER}));
        if counter_of(got.as_str()) != m.counter {
            return Err(format!("host counter {got}, model {}", m.counter));
        }

        let disk = self.ext.read();
        for k in HOST_KEYS.iter().chain(&EXT_KEYS) {
            if disk.get(*k) != m.keys.get(*k) {
                return Err(format!(
                    "extension reads {k} = {:?}, model {:?}",
                    disk.get(*k),
                    m.keys.get(*k)
                ));
            }
        }
        if counter_of(disk.get(COUNTER).map(String::as_str)) != m.counter {
            return Err(format!(
                "extension counter {:?}, model {}",
                disk.get(COUNTER),
                m.counter
            ));
        }
        let queued: Vec<String> =
            parse_pending_actions(disk.get(PENDING_ACTIONS_KEY).map(String::as_str))
                .into_iter()
                .filter_map(|e| e.payload)
                .collect();
        if queued != m.queue {
            return Err(format!("extension queue {queued:?}, model {:?}", m.queue));
        }
        let n = map_nonce(&disk);
        if n < self.nonce {
            return Err(format!("nonce went back {} → {n}", self.nonce));
        }
        self.nonce = n;
        Ok(())
    }
}

#[test]
fn host_and_extension_follow_the_model() {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(24);
    let mut runner = TestRunner::new(Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    });
    let result = runner.run(&prop::collection::vec(action(), 1..24), |steps| {
        let mut case = Case::start();
        for (i, a) in steps.iter().enumerate() {
            if let Err(e) = case.step(a) {
                return Err(TestCaseError::fail(format!("step {i} {a:?}: {e}")));
            }
        }
        Ok(())
    });
    if let Err(e) = result {
        panic!("{e}");
    }
}

/// Given the app host and the widget extension both counting one state key,
/// When 4 host threads `update_items` with `$inc` 100 times each while the extension
/// applies 100 `$inc` of its own, all starting together,
/// Then the counter is exactly 500 for the host and for the extension.
#[test]
fn concurrent_increments_are_all_kept() {
    let app = App::clean();
    let ext = Arc::new(Ext::new());
    ext.reset();
    let widget = app.widget();
    let start = Arc::new(Barrier::new(5));
    std::thread::scope(|s| {
        for _ in 0..4 {
            let (start, widget) = (start.clone(), &widget);
            s.spawn(move || {
                start.wait();
                for _ in 0..100 {
                    widget
                        .update_items(DEFAULT_GROUP, |m| {
                            vec![(
                                COUNTER.into(),
                                Some(inc_layer(m.get(COUNTER).map(String::as_str))),
                            )]
                        })
                        .unwrap();
                }
            });
        }
        let (start, ext) = (start.clone(), ext.clone());
        s.spawn(move || {
            start.wait();
            for _ in 0..100 {
                ext.inc(COUNTER);
            }
        });
    });
    #[cfg(target_os = "macos")]
    widget.flush_store();
    let host = app.ok("get_items", json!({"key": COUNTER}));
    assert_eq!(counter_of(host.as_str()), 500, "{host}");
    assert_eq!(counter_of(ext.read().get(COUNTER).map(String::as_str)), 500);
}
