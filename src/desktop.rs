//! Desktop host (macOS, Windows, Linux): the [`Widget`] struct is a set of state owners
//! (ADR 0012 §1); each owner's file holds its lock and its methods.

use std::sync::Mutex;
use tauri::{plugin::PluginApi, AppHandle, Manager, Runtime, WebviewUrl};

use crate::config::WidgetsPluginConfig;
use crate::error::Error;
use crate::receipt::{receipts_path, ReceiptStore};
use crate::trace::{trace_path, TraceStore};

mod activity;
mod board;
mod delivery;
#[cfg(target_os = "macos")]
pub(crate) mod dock_menu;
mod fetch;
pub(crate) mod island;
mod notify;
pub(crate) mod placement;
pub mod quick_actions;
mod sources;
pub(crate) mod store;
mod window;
mod write;

pub fn init<R: Runtime>(
    app: &AppHandle<R>,
    api: PluginApi<R, Option<WidgetsPluginConfig>>,
    paths: Option<crate::transport::StorePaths>,
) -> crate::Result<Widget<R>> {
    let cfg = api
        .config()
        .clone()
        .unwrap_or_default()
        .with_defaults(&app.config().identifier);
    init_with_config(app, cfg, paths)
}

pub(crate) fn init_with_config<R: Runtime>(
    app: &AppHandle<R>,
    cfg: WidgetsPluginConfig,
    paths: Option<crate::transport::StorePaths>,
) -> crate::Result<Widget<R>> {
    let secrets = crate::secrets::SecretStore::new(
        app.path().app_data_dir().ok(),
        paths.as_ref().and_then(|p| p.secrets_file.clone()),
    );
    if let Some(group) = cfg.app_group.as_deref() {
        secrets.publish_hosts(group, &cfg.secret_hosts);
    }
    let receipts = ReceiptStore::new();
    let trace = TraceStore::new();
    if let Ok(dir) = app.path().app_data_dir() {
        receipts.load_from_path(&receipts_path(&dir));
        trace.load_from_path(&trace_path(&dir));
    }

    let widget = Widget {
        app: app.clone(),
        store: store::Store::open(&cfg, paths)?,
        cfg,
        receipts,
        trace,
        windows: window::Windows::default(),
        activities: activity::Activities::default(),
        gate: crate::store::ListenerGate::new(
            crate::store::now_ms(),
            crate::store::ListenerGate::DEFAULT_FALLBACK_MS,
        ),
        #[cfg(target_os = "windows")]
        board_timers: Mutex::new(std::collections::HashMap::new()),
        poller: delivery::TapPoller::default(),
        window_store: placement::WindowStore::load(
            app.path()
                .app_data_dir()
                .ok()
                .map(|d| d.join("widget-windows.json")),
        ),
        sources: Mutex::new(std::collections::HashMap::new()),
        test_host: Mutex::new(None),
        lifecycle: crate::lifecycle::Tracker::new(app.path().app_data_dir().ok().as_deref()),
        images_lock: Mutex::new(()),
        secrets,
        fetcher: fetch::SourceFetcher::default(),
    };
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    widget.ensure_action_poller();

    // Queued: runs once the plugin state is managed and the event loop turns.
    if widget.cfg.restore_windows_on_start {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(w) = handle.try_state::<Widget<R>>() {
                w.restore_windows();
            }
        });
    }

    Ok(widget)
}

pub struct Widget<R: Runtime> {
    app: AppHandle<R>,
    cfg: WidgetsPluginConfig,
    /// The store map per group: its lock, write queue and transports (`desktop/store.rs`).
    store: store::Store,
    /// Cross-platform render receipts (diagnostics only).
    receipts: ReceiptStore,
    /// Host delivery journal (debug / `WIDGET_DEBUG=1`).
    trace: TraceStore,
    /// Widget windows this plugin opened (`desktop/window.rs`).
    windows: window::Windows,
    /// Running live activities, the island and the notifications (`desktop/activity.rs`).
    activities: activity::Activities,
    /// Hold queued taps until JavaScript listens (see [`crate::store::ListenerGate`]).
    gate: crate::store::ListenerGate,
    /// Widgets Board rebuild timers: widget id → generation of the live one.
    #[cfg(target_os = "windows")]
    board_timers: Mutex<std::collections::HashMap<String, u64>>,
    /// The tap poller (`desktop/delivery.rs`).
    poller: delivery::TapPoller,
    /// Remembered window positions + open window set (`widget-windows.json`).
    window_store: placement::WindowStore,
    /// Poll / listen data sources: widget id → generation of the live one.
    sources: Mutex<std::collections::HashMap<String, u64>>,
    /// Clock and cursor of the background threads in tests ([`crate::clock::TestHost`]).
    test_host: Mutex<Option<std::sync::Arc<dyn crate::clock::TestHost>>>,
    /// Lifecycle listeners and the acked placement snapshot (ADR 0008 §2).
    lifecycle: crate::lifecycle::Tracker,
    /// One image store writer at a time (ADR 0008 §3).
    images_lock: Mutex<()>,
    /// Widget secrets for `source` headers (ADR 0008 §4).
    secrets: crate::secrets::SecretStore,
    /// Host-side `source` fetches of windows and Board cards (ADR 0008 §4, §5).
    fetcher: fetch::SourceFetcher,
}

/// Protocol name registered by the plugin for the built-in widget renderer.
pub(crate) const BUILTIN_PROTOCOL: &str = "widgetview";

/// Percent-encode a query component (RFC 3986 unreserved left as-is).
fn encode_query_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char);
            }
            _ => {
                use std::fmt::Write as _;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

/// Origin the `widgetview` protocol is served from. WebView2 (Windows) serves a custom
/// protocol only at `http(s)://<name>.localhost`, the scheme chosen per webview: widget
/// windows are built with `use_https_scheme(true)`, and `widget-src/render/image-source.ts`
/// (`storeBase`) uses the same origin.
fn builtin_origin(windows: bool) -> String {
    if windows {
        format!("https://{BUILTIN_PROTOCOL}.localhost")
    } else {
        format!("{BUILTIN_PROTOCOL}://localhost")
    }
}

fn builtin_widget_url(group: &str, size: &str, widget_id: &str, instance: &str) -> WebviewUrl {
    let url_str = format!(
        "{}/?group={}&size={}&widgetId={}&instance={}",
        builtin_origin(cfg!(target_os = "windows")),
        encode_query_component(group),
        encode_query_component(size),
        encode_query_component(widget_id),
        encode_query_component(instance)
    );
    WebviewUrl::External(url_str.parse().expect("invalid built-in widget URL"))
}

/// Device language for the Widgets Board card: `LC_ALL` / `LC_MESSAGES` / `LANG` when set
/// (developer override), else the Windows user locale (`GetUserDefaultLocaleName`, BCP-47).
#[cfg(target_os = "windows")]
fn windows_locale() -> String {
    if let Some(v) = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
    {
        return v.split('.').next().unwrap_or_default().to_string();
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
    }
    let mut buf = [0u16; 85]; // LOCALE_NAME_MAX_LENGTH
                              // SAFETY: the buffer is valid for `len` UTF-16 units; the call writes at most that.
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if n > 1 {
        String::from_utf16_lossy(&buf[..(n - 1) as usize])
    } else {
        String::new()
    }
}

/// Desktop live-activity window size (logical px).
const ACTIVITY_WINDOW_SIZE: (f64, f64) = (340.0, 128.0);

/// Window label for an activity id. `.` is not allowed in Tauri labels; `_` is doubled
/// first so `a.b` (`a_db`) and `a_b` (`a__b`) never share a window.
/// Logical top-left of the `n`-th activity window: stacked down the work area's right edge.
fn activity_slot(area_x: f64, area_y: f64, area_w: f64, n: usize) -> (f64, f64) {
    const MARGIN: f64 = 16.0;
    let (w, h) = ACTIVITY_WINDOW_SIZE;
    (
        area_x + area_w - w - MARGIN,
        area_y + MARGIN + n as f64 * (h + 8.0),
    )
}

fn activity_window_label(id: &str) -> String {
    format!("activity-{}", id.replace('_', "__").replace('.', "_d"))
}

/// The process main thread runs the event loop on every desktop platform.
fn on_main_thread() -> bool {
    std::thread::current().name() == Some("main")
}

/// `d` on the app's test clock when one is installed, else real time.
fn bg_pause<R: Runtime>(app: &AppHandle<R>, d: std::time::Duration) {
    let host = app.try_state::<Widget<R>>().and_then(|w| w.test_host());
    crate::clock::pause(host.as_deref(), d);
}

impl<R: Runtime> Widget<R> {
    /// The group commands use when they omit `group`: this app's `plugins.widgets.appGroup`
    /// (defaulted to `group.<identifier>`).
    pub fn default_group(&self) -> Option<&str> {
        self.cfg.app_group.as_deref()
    }

    /// Group for a command: the requested one (validated) or [`Self::default_group`].
    pub fn resolve_group(&self, requested: Option<&str>) -> crate::Result<String> {
        crate::group::resolve_group_with(requested, self.default_group())
    }

    /// Test seam: run the background threads (island hover poller, delayed activity
    /// dismissal, macOS tap poller) on `host`'s clock and cursor. Threads pick it up at
    /// their next wait; the tap poller, already in a real-time wait, is woken for it.
    #[doc(hidden)]
    pub fn set_test_host(&self, host: std::sync::Arc<dyn crate::clock::TestHost>) {
        *self.test_host.lock().unwrap() = Some(host);
        self.wake_tap_poller();
    }

    pub(crate) fn test_host(&self) -> Option<std::sync::Arc<dyn crate::clock::TestHost>> {
        self.test_host.lock().unwrap().clone()
    }

    /// Now on the listener gate's clock: with a test host, the gate's start plus the host's
    /// elapsed time (so the fallback opens only when a test moves that clock), else real time.
    pub(crate) fn gate_now(&self) -> u64 {
        match self.test_host() {
            Some(h) => self.gate.started_ms() + h.elapsed().as_millis() as u64,
            None => crate::store::now_ms(),
        }
    }

    /// Register native widget provider ids.
    ///
    /// | Platform | Behaviour |
    /// |---|---|
    /// | Android | stores fully-qualified provider class names |
    /// | iOS / macOS | stores WidgetKit kind strings (advisory) |
    /// | Desktop | **no-op**, accepted for API symmetry |
    pub fn set_register_widget(&self, _widgets: Vec<String>) -> crate::Result<bool> {
        // Desktop has no native provider registry; accept for API symmetry.
        Ok(true)
    }

    /// Request that the OS show the "add widget" / pin UI.
    ///
    /// | Platform | Behaviour |
    /// |---|---|
    /// | Android | opens the pin-widget flow |
    /// | iOS / macOS | no native pin API — returns `Ok` from the mobile bridge |
    /// | Desktop | **error** — use [`Self::create_widget_window`] instead |
    pub fn request_widget(&self) -> crate::Result<bool> {
        Err(Error::Unsupported(
            "Use create_widget_window on desktop".into(),
        ))
    }

    /// The image store of `group` (ADR 0008 §3): on macOS next to the data file the widget
    /// extension shares, elsewhere `<app data>/widget-images`.
    pub(crate) fn image_store(&self, group: &str) -> crate::Result<crate::images::ImageStore> {
        #[cfg(target_os = "macos")]
        let dir = crate::macos_transport::images_dir(&self.store.paths, group);
        #[cfg(not(target_os = "macos"))]
        let dir = {
            let _ = group;
            self.app
                .path()
                .app_data_dir()
                .map_err(|e| Error::Io(e.to_string()))?
                .join(crate::images::DIR_NAME)
        };
        Ok(crate::images::ImageStore::new(
            dir,
            crate::images::MAX_TOTAL_BYTES,
        ))
    }

    /// `preload_images`: store each image under its key ([`crate::images::ImageStore::preload`]).
    pub fn preload_images(
        &self,
        group: &str,
        items: &[crate::images::ImageItem],
    ) -> crate::Result<Vec<crate::images::Preloaded>> {
        let _one = self.images_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.image_store(group)?
            .preload(items, &crate::images::http_fetch)
    }

    /// `clear_images`: delete `keys` (all when `None`); how many files went.
    pub fn clear_images(&self, group: &str, keys: Option<&[String]>) -> crate::Result<usize> {
        let _one = self.images_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.image_store(group)?.clear(keys)
    }

    /// Store a widget secret (ADR 0008 §4): Keychain (macOS), DPAPI file (Windows), 0600
    /// file (Linux). Shown placements whose source header names it fetch again now.
    pub fn set_widget_secret(&self, group: &str, name: &str, value: &str) -> crate::Result<()> {
        crate::secrets::validate_name(name)?;
        crate::secrets::validate_value(value)?;
        self.secrets.set(group, name, value)?;
        self.source_secret_changed(group, name);
        Ok(())
    }

    /// Delete a widget secret; `true` when one was stored. Placements naming it fetch
    /// again (they report `secret-missing`, the cache stays).
    pub fn delete_widget_secret(&self, group: &str, name: &str) -> crate::Result<bool> {
        crate::secrets::validate_name(name)?;
        let deleted = self.secrets.delete(group, name)?;
        if deleted {
            self.source_secret_changed(group, name);
        }
        Ok(deleted)
    }

    /// The image store of `group` changed: Windows rebuilds the group's Board cards (they
    /// carry store images inlined), then, unless `skip_reload`, every widget reloads (like
    /// `setWidgetData`).
    // ponytail: reloads all widgets, not only those naming a changed key; filter when reloads cost.
    pub fn images_changed(&self, group: &str, skip_reload: bool) -> crate::Result<()> {
        #[cfg(target_os = "windows")]
        if let Ok(map) = self.read_view(group) {
            for id in map
                .keys()
                .filter_map(|k| k.strip_prefix(crate::store::CONFIG_KEY_PREFIX))
            {
                if let Ok(Some(cfg)) = self.get_widget_config(group, id) {
                    let _ = self.write_board_card(&cfg, group, id);
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = group;
        if !skip_reload {
            self.reload_all_timelines()?;
        }
        Ok(())
    }

    /// The `widgetview` protocol's answer to `/images/<key>?group=<group>`: a stored image
    /// for the desktop renderer, else 404. Keys and groups are unreserved URL characters, so
    /// nothing is percent-decoded (an encoded one fails validation). Public for tests
    /// (MockRuntime serves no protocol).
    #[doc(hidden)]
    pub fn image_response(&self, uri: &tauri::http::Uri) -> tauri::http::Response<Vec<u8>> {
        let group = uri
            .query()
            .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("group=")))
            .filter(|g| !g.is_empty());
        let bytes = uri
            .path()
            .strip_prefix("/images/")
            .and_then(|key| {
                let group = self.resolve_group(group).ok()?;
                self.image_store(&group).ok()?.read(key)
            })
            .and_then(|b| crate::images::sniff(&b).map(|mime| (b, mime)));
        let builder = tauri::http::Response::builder().header("cache-control", "no-cache");
        match bytes {
            Some((b, mime)) => builder.header("content-type", mime).body(b),
            None => builder.status(404).body(Vec::new()),
        }
        .unwrap_or_default()
    }

    /// Run `f` on the main thread (AppKit / GTK calls) and wait for its result.
    pub(crate) fn on_main<T: Send + 'static>(
        &self,
        f: impl FnOnce(&AppHandle<R>) -> T + Send + 'static,
    ) -> Option<T> {
        #[cfg(all(target_os = "linux", feature = "linux"))]
        if gtk::glib::MainContext::default().is_owner() {
            return Some(f(&self.app));
        }
        if on_main_thread() {
            return Some(f(&self.app));
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let app = self.app.clone();
        self.app
            .run_on_main_thread(move || {
                let _ = tx.send(f(&app));
            })
            .ok()?;
        rx.recv().ok()
    }

    /// The app exits (`RunEvent::Exit`): queued store writes reach the files, the tap
    /// poller stops (it holds the app handle, so nothing else would end it) and does not
    /// start again.
    pub fn on_exit(&self) {
        self.lifecycle.stop();
        self.source_stop();
        #[cfg(target_os = "macos")]
        self.flush_store();
        self.stop_tap_poller();
    }
}

#[cfg(test)]
mod builtin_url_tests {
    // Stays in src: `activity_window_label`, `encode_query_component`, `activity_slot` are private.
    use super::*;
    use proptest::prelude::*;

    /// Inverse of `activity_window_label` (`__` → `_`, `_d` → `.`), None if not a label.
    fn decode_label(label: &str) -> Option<String> {
        let mut out = String::new();
        let mut it = label.strip_prefix("activity-")?.chars();
        while let Some(c) = it.next() {
            match c {
                '_' => match it.next()? {
                    '_' => out.push('_'),
                    'd' => out.push('.'),
                    _ => return None,
                },
                c => out.push(c),
            }
        }
        Some(out)
    }

    proptest! {
        /// Query components: unreserved bytes pass through, everything else is `%XX`, so a
        /// value can never inject `&` / `=` and percent-decoding gives the input back; the
        /// built-in URL parses with exactly the four parameters given.
        /// Activity window labels decode back to the id, so two ids never share a window.
        #[test]
        fn query_encoding_and_activity_labels_are_reversible(
            v in "[a-zA-Z0-9._~&=/?# %-]{0,16}",
            id in "[a-z._]{0,10}",
        ) {
            let enc = encode_query_component(&v);
            prop_assert!(!enc.contains(['&', '=', '?', '#', ' ', '/']), "{}", enc);
            let decoded: Vec<u8> = {
                let b = enc.as_bytes();
                let mut out = Vec::new();
                let mut i = 0;
                while i < b.len() {
                    if b[i] == b'%' {
                        out.push(u8::from_str_radix(&enc[i + 1..i + 3], 16).unwrap());
                        i += 3;
                    } else {
                        out.push(b[i]);
                        i += 1;
                    }
                }
                out
            };
            prop_assert_eq!(String::from_utf8(decoded).unwrap(), v.clone());
            let WebviewUrl::External(url) = builtin_widget_url(&v, "small", "w", "1") else {
                panic!("external url")
            };
            let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
            prop_assert_eq!(pairs.len(), 4);
            prop_assert_eq!(&pairs[0], &("group".to_string(), v.clone()));
            prop_assert_eq!(&pairs[2], &("widgetId".to_string(), "w".to_string()));

            prop_assert_eq!(decode_label(&activity_window_label(&id)), Some(id));
        }
    }

    /// Fixed examples of the same rules, plus where stacked activity windows go.
    #[test]
    fn encoding_label_and_slot_examples() {
        // The origin widget windows load from (https on Windows, see `builtin_origin`).
        assert_eq!(builtin_origin(true), "https://widgetview.localhost");
        assert_eq!(builtin_origin(false), "widgetview://localhost");
        let WebviewUrl::External(url) = builtin_widget_url("g", "small", "w", "i") else {
            panic!("external url")
        };
        assert!(url
            .as_str()
            .starts_with(&builtin_origin(cfg!(target_os = "windows"))));
        assert_eq!(
            encode_query_component("small&widgetId=hijack"),
            "small%26widgetId%3Dhijack"
        );
        assert_eq!(encode_query_component("a=b&c"), "a%3Db%26c");
        assert_eq!(
            encode_query_component("group.com.example.app"),
            "group.com.example.app"
        );
        assert_eq!(encode_query_component("weather_1"), "weather_1");
        assert_eq!(activity_window_label("a.b"), "activity-a_db");
        assert_eq!(activity_window_label("a_b"), "activity-a__b");
        assert_ne!(activity_window_label("a_d"), activity_window_label("a.d"));
        assert_ne!(activity_window_label("x_.y"), activity_window_label("x._y"));
        let (w, h) = ACTIVITY_WINDOW_SIZE;
        // Second monitor at x=1920, menu bar 25 pt: inside that work area, stacked.
        assert_eq!(
            activity_slot(1920.0, 25.0, 1440.0, 1),
            (1920.0 + 1440.0 - w - 16.0, 25.0 + 16.0 + h + 8.0)
        );
    }
}
