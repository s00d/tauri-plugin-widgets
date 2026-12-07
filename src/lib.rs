//! # tauri-plugin-widgets
//!
//! A Tauri v2 plugin for building native widgets on Android, iOS, macOS,
//! Windows, and Linux from a single JSON UI configuration.
//!
//! Empty placeholders for Adaptive Cards are avoided when the `rasterize`
//! feature is enabled (chart/canvas/gauge/shape/zstack/gradients → PNG).
//!
//! ## Overview
//!
//! - **Widget Config API** — send a declarative [`WidgetConfig`](models::WidgetConfig)
//!   describing layouts and elements. The native widget renders it using
//!   SwiftUI (Apple), RemoteViews (Android), or HTML/CSS (desktop).
//!
//! - **Data API** — key-value storage shared with native widget extensions
//!   via the App Group shared container (Apple), SharedPreferences (Android),
//!   or JSON files (desktop).
//!
//! - **Desktop widget windows** — frameless, transparent Tauri webview windows
//!   that render the same JSON config as HTML/CSS.
//!
//! ## Architecture
//!
//! The plugin acts as a **library**, not a builder. It does NOT compile or
//! inject widget extensions at runtime. Instead, it provides:
//!
//! 1. **Rust side** — commands for data storage and WidgetKit reload
//! 2. **Swift Package** (`swift/TauriWidgets`) — public SwiftUI views and
//!    models that developers import into their own Widget Extension target
//! 3. **Templates** (`templates/`) — ready-to-use scripts and Swift files
//!
//! This follows Apple's guidelines: the extension is built by Xcode, signed
//! with the developer's certificate, and included in the app bundle at
//! compile time.
//!
//! ## Quick Start (Rust)
//!
//! ```no_run
//! tauri::Builder::default()
//!     .plugin(tauri_plugin_widgets::init());
//! ```
//!
//! ## iOS Setup
//!
//! 1. Open `gen/apple/*.xcodeproj` in Xcode
//! 2. File → New → Target → Widget Extension
//! 3. Add `swift/` as a Local Swift Package dependency
//! 4. Add `TauriWidgets` library to the Widget Extension target
//! 5. Enable **App Groups** in both targets (App + Widget Extension)
//! 6. Use the template from `templates/ios-widget/MyWidget.swift`
//!
//! ## macOS Setup ("Satellite Project")
//!
//! Tauri for macOS does not generate an `.xcodeproj`, so the widget
//! extension must be built as a separate Xcode project:
//!
//! 1. Create `src-tauri/widget-extension/` with an Xcode project
//!    containing a Widget Extension target
//! 2. Add `swift/` as a Local Swift Package dependency
//! 3. Enable **App Groups** in both the main app entitlements and
//!    the widget extension entitlements
//! 4. `build-widget.sh` runs via `beforeBundleCommand` (builds + signs `.appex`)
//! 5. `bundle.macOS.files` copies the `.appex` into `Contents/PlugIns/`
//!    during a normal `tauri build` (Tauri nested-codesigns PlugIns)
//! 6. `plugins.widgets.transport` defaults to `widgetContainer` on macOS (works ad-hoc
//!    and Developer ID); set `appGroup` only for a sandboxed Mac App Store host
//!
//! ## Rust API
//!
//! Build a config with typed helpers (compile-checked, not executed here):
//!
//! ```
//! use tauri_plugin_widgets::models::{text, vstack, WidgetConfig};
//!
//! let _cfg = WidgetConfig::small(vstack(vec![
//!     text("72°").font_size(36.0).into(),
//! ]));
//! ```
//!
//! Then call [`WidgetExt::widget`] on an `AppHandle` to `set_widget_config` /
//! `reload_all_timelines` (requires a running Tauri app).

#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(missing_docs)]

#[cfg(mobile)]
use tauri::RunEvent;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime,
};

#[cfg(desktop)]
use std::borrow::Cow;

#[cfg(desktop)]
#[allow(missing_docs)]
#[cfg_attr(docsrs, doc(cfg(desktop)))]
pub mod desktop;
#[cfg(mobile)]
#[allow(missing_docs)]
#[cfg_attr(docsrs, doc(cfg(mobile)))]
pub mod mobile;

/// Adaptive Cards transpiler (Windows Widgets Board).
#[allow(missing_docs)]
pub mod adaptive_card;
/// Outcomes for `set_widget_config` (written / reload / skip).
pub mod apply;
/// Widgets Board card and taps over one store map (host and provider helper).
pub mod board;
/// Element × platform capability matrix.
#[allow(missing_docs)]
pub mod capabilities;
/// Time of the plugin: the clock and its test seam (ADR 0012 §3).
pub mod clock;
/// The one stored-value format (ADR 0015).
pub mod codec;
/// TypeScript IR emitter (`gen-ts`).
#[allow(missing_docs)]
pub mod codegen;
mod commands;
/// Plugin configuration (`plugins.widgets` in `tauri.conf.json`).
pub mod config;
/// Plugin error type.
pub mod error;
/// Fail-closed validation for widget `group` identifiers.
pub mod group;
/// SF Symbol → Material / emoji resolve for non-Apple hosts.
pub mod icons;
/// Host-side remote image prefetch for WidgetKit / desktop store writes.
pub mod image_prefetch;
/// Image store: images preloaded into a folder the widgets read by key (ADR 0008 §3).
pub mod images;
/// Placement lifecycle events: acked snapshot + diff (ADR 0008 §2).
pub mod lifecycle;
/// Every contract limit (ADR 0012).
mod limits;
/// Widget IR models (`WidgetConfig`, `WidgetElement`, …).
///
/// Element structs and their fields carry rustdoc used by `schemars` / docs site.
pub mod models;
/// Host-side IR normalization (`textStyle` → points, semantic colors → adaptive hex).
pub mod normalize;
/// Ordered event delivery (ADR 0012 §3).
mod outbox;
/// SVG / PNG helpers for Adaptive Cards fallbacks.
#[allow(missing_docs)]
pub mod rasterize;
/// Render receipts written by native / desktop surfaces.
pub mod receipt;
/// Render-time resolution: scheduled entries and `{{…}}` placeholders.
pub mod resolve;
/// The scheduler: the plugin's timers as keyed jobs (ADR 0012 §3).
mod schedule;
/// Widget secrets for `source` headers (ADR 0008 §4).
pub mod secrets;
/// Canonical layout dumps for snapshot tests.
pub mod snapshot;
/// Shared key-value store helpers and action envelopes.
pub mod store;
/// Controls and quick actions (ADR 0010): manifest checks, store keys, `handle_args`.
pub mod surfaces;
/// Host black-box journal (`WIDGET_DEBUG` / debug builds).
pub mod trace;
/// macOS / desktop config transport selection.
pub mod transport;
/// The shared config / data / instances write core (ADR 0012 §2).
mod write;

/// Test support (feature `test-support`): not public API.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support;

#[cfg(target_os = "windows")]
#[allow(missing_docs)]
#[cfg_attr(docsrs, doc(cfg(windows)))]
pub mod windows;

#[cfg(all(target_os = "linux", feature = "linux"))]
#[allow(missing_docs)]
#[cfg_attr(docsrs, doc(cfg(all(target_os = "linux", feature = "linux"))))]
pub mod linux;

#[cfg(target_os = "macos")]
#[allow(missing_docs)]
#[cfg_attr(docsrs, doc(cfg(macos)))]
pub mod macos_transport;

pub use adaptive_card::{to_adaptive_card, to_adaptive_card_for_size, TranspileResult};
pub use apply::{ApplyOutcome, ReloadOutcome, SkipReason};
pub use config::{TransportKind, WidgetsPluginConfig};
/// Tray-menu helper for desktop quick actions (ADR 0010).
#[cfg(desktop)]
pub use desktop::quick_actions;
pub use error::{Error, Result};
pub use receipt::{SkippedElement, WidgetRenderReceipt};
pub use store::WidgetActionEnvelope;
#[cfg(desktop)]
pub use surfaces::handle_args;
pub use trace::{TraceEntry, TraceEvent, WidgetTrace};
pub use transport::{Receipt, Transport};

#[cfg(desktop)]
pub use desktop::Widget;
#[cfg(mobile)]
pub use mobile::Widget;

/// Extension trait for convenient access from any Tauri manager.
pub trait WidgetExt<R: Runtime> {
    /// Returns the managed [`Widget`] state.
    fn widget(&self) -> &Widget<R>;
}

impl<R: Runtime, T: Manager<R>> WidgetExt<R> for T {
    fn widget(&self) -> &Widget<R> {
        self.state::<Widget<R>>().inner()
    }
}

/// Initialize the widgets plugin. Register it with `tauri::Builder::plugin()`.
pub fn init<R: Runtime>() -> TauriPlugin<R, Option<WidgetsPluginConfig>> {
    plugin(None, None, clock::Time::default())
}

/// [`init`] with the macOS store files placed by the caller instead of
/// [`transport::StorePaths::from_env`] (tests: one sandbox per process). Ignored elsewhere.
pub fn init_with_store_paths<R: Runtime>(
    paths: transport::StorePaths,
) -> TauriPlugin<R, Option<WidgetsPluginConfig>> {
    plugin(Some(paths), None, clock::Time::default())
}

/// [`init_with_store_paths`] whose desktop quick actions are shown by `shell` instead of
/// the platform's jump list / Dock menu, which the plugin then never touches (tests: a
/// fake shell; an app: its own surface). Mobile ignores the shell.
pub fn init_with_store_paths_and_shell<R: Runtime>(
    paths: transport::StorePaths,
    shell: Box<dyn surfaces::QuickActionShell>,
) -> TauriPlugin<R, Option<WidgetsPluginConfig>> {
    plugin(Some(paths), Some(shell), clock::Time::default())
}

/// The desktop's own quick-action surface: Dock menu (macOS), jump list (Windows), none
/// (Linux: `.desktop` actions are static).
#[cfg(desktop)]
fn platform_shell<R: Runtime>(app: &tauri::AppHandle<R>) -> Box<dyn surfaces::QuickActionShell> {
    #[cfg(target_os = "macos")]
    return Box::new(desktop::dock_menu::install(app));
    #[cfg(target_os = "windows")]
    return {
        let _ = app;
        Box::new(windows::jump_list::JumpList)
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return {
        let _ = app;
        Box::new(surfaces::NoShell)
    };
}

fn plugin<R: Runtime>(
    paths: Option<transport::StorePaths>,
    shell: Option<Box<dyn surfaces::QuickActionShell>>,
    time: clock::Time,
) -> TauriPlugin<R, Option<WidgetsPluginConfig>> {
    // Started by the Widgets Board provider with the app closed: do its one job, exit.
    #[cfg(target_os = "windows")]
    windows::board_helper::run_if_requested();
    let builder = Builder::<R, Option<WidgetsPluginConfig>>::new("widgets")
        .invoke_handler(tauri::generate_handler![
            commands::store::set_items,
            commands::store::get_items,
            commands::windows::set_register_widget,
            commands::store::reload_all_timelines,
            commands::store::reload_timelines,
            commands::windows::request_widget,
            commands::windows::create_widget_window,
            commands::windows::close_widget_window,
            commands::store::set_widget_config,
            commands::store::set_widget_config_from_path,
            commands::store::get_widget_config,
            commands::delivery::widget_action,
            commands::delivery::poll_pending_actions,
            commands::delivery::report_receipt,
            commands::delivery::get_widget_diagnostics,
            commands::delivery::get_widget_trace,
            commands::delivery::flush_widget_trace,
            commands::store::set_widget_data,
            commands::store::set_widget_instances,
            commands::windows::get_active_widgets,
            commands::activity::start_activity,
            commands::activity::update_activity,
            commands::activity::end_activity,
            commands::activity::list_activities,
            commands::activity::activity_island,
            commands::activity::get_activity_push_to_start_token,
            commands::activity::get_activity_push_token,
            commands::store::set_widget_state,
            commands::store::get_widget_state,
            commands::store::apply_widget_tap,
            commands::activity::register_activity_template,
            commands::store::get_widget_push_token,
            commands::activity::can_promote_activities,
            commands::activity::open_activity_promotion_settings,
            commands::activity::check_activity_permission,
            commands::activity::request_activity_permission,
            commands::delivery::sync_widget_lifecycle,
            commands::store::preload_images,
            commands::store::clear_images,
            commands::store::set_widget_secret,
            commands::store::delete_widget_secret,
            commands::windows::refresh_widget_source,
            commands::surfaces::set_controls,
            commands::surfaces::get_controls,
            commands::surfaces::reload_controls,
            commands::surfaces::get_active_controls,
            commands::surfaces::request_add_control,
            commands::surfaces::get_control_push_tokens,
            commands::surfaces::set_quick_actions,
            commands::surfaces::get_quick_actions,
            commands::surfaces::pin_quick_action,
            commands::surfaces::get_watch_status,
        ])
        .setup(move |app, api| {
            app.manage(surfaces::Surfaces::new(api.config().as_ref()));
            #[cfg(mobile)]
            let widget = {
                let _ = paths;
                mobile::init(app, api, time.clone())?
            };
            #[cfg(desktop)]
            let widget = desktop::init(app, api, paths, time.clone())?;
            app.manage(widget);
            #[cfg(desktop)]
            app.state::<Widget<R>>().restore_on_start();
            // Desktop: the platform's quick-action surface shows the manifest's static items
            // and the stored dynamic ones from the start.
            // A caller's shell (tests, an app's own surface) replaces the platform's, which
            // is then never touched.
            #[cfg(mobile)]
            let _ = shell;
            #[cfg(desktop)]
            {
                let shell = shell.unwrap_or_else(|| platform_shell(app));
                if let Err(e) = surfaces::install_quick_action_shell(app, shell) {
                    log::warn!("quick actions: {e}");
                }
            }
            Ok(())
        });

    // A page that reloads or navigates away loses its JavaScript listeners without
    // unlistening: its lifecycle listeners go with it, and its tap streams close until the
    // new page polls (ADR 0012 core 8).
    let builder = builder.on_page_load(|webview, payload| {
        if payload.event() == tauri::webview::PageLoadEvent::Started {
            if let Some(widget) = webview.try_state::<Widget<R>>() {
                widget
                    .inner()
                    .page_load_started(webview.label(), payload.url().as_str());
            }
        }
    });

    #[cfg(mobile)]
    let builder = builder.on_event(|app, event| match event {
        // iOS scene lifecycle (tao 0.35+, required by the iOS 27 SDK): a return to the
        // foreground is only a window event, `RunEvent::Resumed` never comes. A window that
        // gains focus (scene became active) drains taps queued in the background too.
        RunEvent::Ready
        | RunEvent::Resumed
        | RunEvent::WindowEvent {
            event: tauri::WindowEvent::Focused(true),
            ..
        } => {
            if let Some(widget) = app.try_state::<Widget<R>>() {
                widget.inner().drain_pending_actions_to_events();
                widget.inner().sync_lifecycle_all();
            }
        }
        RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } => {
            if let Some(widget) = app.try_state::<Widget<R>>() {
                widget.inner().webview_destroyed(label);
            }
        }
        _ => {}
    });

    // Desktop: queued store writes reach the files and the action poller stops before
    // the process ends.
    #[cfg(desktop)]
    let builder = builder.on_event(|app, event| {
        if let tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } = event
        {
            if let Some(widget) = app.try_state::<Widget<R>>() {
                widget.inner().webview_destroyed(label);
                widget.inner().source_hidden(label);
            }
        }
        if let tauri::RunEvent::Exit = event {
            if let Some(widget) = app.try_state::<Widget<R>>() {
                widget.inner().on_exit();
            }
        }
    });

    #[cfg(desktop)]
    let builder =
        builder.register_uri_scheme_protocol(desktop::BUILTIN_PROTOCOL, |ctx, request| {
            const HTML: &[u8] = include_bytes!("../widget.html");
            // Image store files for the renderer (ADR 0008 §3).
            if request.uri().path().starts_with("/images/") {
                if let Some(widget) = ctx.app_handle().try_state::<Widget<R>>() {
                    return widget.inner().image_response(request.uri()).map(Cow::Owned);
                }
            }
            tauri::http::Response::builder()
                .header("content-type", "text/html; charset=utf-8")
                .body(Cow::Borrowed(HTML))
                .unwrap()
        });

    builder.build()
}
