//! Running live activities (ADR 0012 §1 owner `Activities`): the island, activity
//! windows and notifications.

use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::Widget;
use crate::error::Error;
use crate::models::{WidgetConfig, WidgetWindowConfig};

use super::{activity_slot, activity_window_label, ACTIVITY_WINDOW_SIZE};

use std::collections::HashMap;
use std::sync::Mutex;

/// Running live activities (ADR 0012 §1 owner): ids, last timestamps, the island and the
/// notification handles.
#[derive(Default)]
pub(crate) struct Activities {
    /// Running live activities: id → group.
    pub(crate) running: Mutex<HashMap<String, String>>,
    /// Last applied `timestamp` per running activity (out-of-order guard, as iOS / Android).
    pub(crate) ts: Mutex<HashMap<String, u64>>,
    /// Activities on the top-centre island window (`activitySurface: "island"`).
    pub(crate) island: Mutex<super::island::Island>,
    /// Live activities shown as notifications.
    pub(crate) notifier: super::notify::Notifier,
}

impl<R: Runtime> Widget<R> {
    /// Desktop surface, by `plugins.widgets.activitySurface`:
    /// - `"island"` (default): a black pill at the top centre of the primary display that
    ///   wraps the notch on notched Macs and expands on hover ([`island`]);
    /// - `"window"`: a small always-on-top window in the top-right corner drawing the
    ///   activity layout;
    /// - `"notification"` (feature `notify`, Linux / Windows): a system notification.
    ///
    /// When no window can open, a system notification instead (feature `notify`).
    pub fn start_activity(
        &self,
        content: crate::models::ActivityContent,
        group: &str,
    ) -> crate::Result<crate::models::ActivityHandle> {
        let id = content.id.clone();
        self.write_activity(&content, group)?;
        // A start always applies; a fresh one forgets a timestamp left by a failed start.
        let running = self.activities.running.lock().unwrap().contains_key(&id);
        match content.timestamp {
            Some(ts) => {
                self.activities.ts.lock().unwrap().insert(id.clone(), ts);
            }
            None if !running => {
                self.activities.ts.lock().unwrap().remove(&id);
            }
            None => {}
        }
        let handle = crate::models::ActivityHandle {
            id: id.clone(),
            surface: "desktop".into(),
            push_token: None,
        };
        let notified = crate::models::ActivityHandle {
            surface: "notification".into(),
            ..handle.clone()
        };
        // Already running: the config push redraws its window in place.
        if self.activities.running.lock().unwrap().contains_key(&id) {
            if self.activities.island.lock().unwrap().contains(&id) {
                self.activities
                    .island
                    .lock()
                    .unwrap()
                    .upsert(content, group);
                self.island_refresh()?;
                return Ok(handle);
            }
            if self.activities.notifier.has(&id) {
                self.notify_activity(&content)?;
                return Ok(notified);
            }
            return Ok(handle);
        }
        let surface = self.cfg.activity_surface.as_deref().unwrap_or("island");
        if surface == "notification" && super::notify::Notifier::AVAILABLE {
            match self.notify_activity(&content) {
                Ok(()) => {
                    self.activities
                        .running
                        .lock()
                        .unwrap()
                        .insert(id, group.to_string());
                    return Ok(notified);
                }
                Err(e) => log::warn!("widgets: activity notification failed ({e}); using a window"),
            }
        }
        if surface != "window" && surface != "notification" {
            self.activities
                .island
                .lock()
                .unwrap()
                .upsert(content.clone(), group);
            self.activities
                .running
                .lock()
                .unwrap()
                .insert(id.clone(), group.to_string());
            match self.island_refresh() {
                Ok(()) => return Ok(handle),
                Err(e) => {
                    self.activities.island.lock().unwrap().remove(&id);
                    self.activities.running.lock().unwrap().remove(&id);
                    if !super::notify::Notifier::AVAILABLE {
                        return Err(e);
                    }
                    log::warn!("widgets: activity island failed ({e}); using a notification");
                    self.notify_activity(&content)?;
                    self.activities
                        .running
                        .lock()
                        .unwrap()
                        .insert(id, group.to_string());
                    return Ok(notified);
                }
            }
        }
        let (x, y) = self.activity_origin();
        let opened = self.create_widget_window(WidgetWindowConfig {
            label: activity_window_label(&id),
            url: None,
            width: ACTIVITY_WINDOW_SIZE.0,
            height: ACTIVITY_WINDOW_SIZE.1,
            x,
            y,
            always_on_top: true,
            skip_taskbar: true,
            group: Some(group.to_string()),
            widget_id: Some(crate::models::activity_widget_id(&id)),
            size: Some("medium".into()),
            // Stacked by `activity_origin`, not where a previous run was dragged.
            remember_position: Some(false),
            ..Default::default()
        });
        let handle = match opened {
            Ok(_) => handle,
            // No window possible (headless session, …): fall back to a notification.
            Err(e) if super::notify::Notifier::AVAILABLE => {
                log::warn!("widgets: activity window failed ({e}); using a notification");
                self.notify_activity(&content)?;
                notified
            }
            Err(e) => return Err(e),
        };
        self.activities
            .running
            .lock()
            .unwrap()
            .insert(id, group.to_string());
        Ok(handle)
    }

    pub fn update_activity(
        &self,
        content: crate::models::ActivityContent,
        group: &str,
    ) -> crate::Result<bool> {
        if !self
            .activities
            .running
            .lock()
            .unwrap()
            .contains_key(&content.id)
        {
            return Err(Error::new(format!(
                "activity \"{}\" is not running",
                content.id
            )));
        }
        // Out of order: an update older than the last applied one is dropped (`false`).
        if let Some(ts) = content.timestamp {
            let mut last = self.activities.ts.lock().unwrap();
            if last.get(&content.id).is_some_and(|prev| ts < *prev) {
                return Ok(false);
            }
            last.insert(content.id.clone(), ts);
        }
        // Cheap on macOS too: the store write is queued (see `PersistQueue`).
        self.write_activity(&content, group)?;
        if self.activities.notifier.has(&content.id) {
            self.notify_activity(&content)?;
        }
        let on_island = self.activities.island.lock().unwrap().contains(&content.id);
        if on_island {
            self.activities
                .island
                .lock()
                .unwrap()
                .upsert(content, group);
            self.island_refresh()?;
        }
        Ok(true)
    }

    pub(crate) fn notify_activity(
        &self,
        content: &crate::models::ActivityContent,
    ) -> crate::Result<()> {
        let config = self.app.config();
        let app_name = if cfg!(target_os = "windows") {
            // Toast AppUserModelID.
            config.identifier.as_str()
        } else {
            config.product_name.as_deref().unwrap_or(&config.identifier)
        };
        self.activities.notifier.show(app_name, content)
    }

    pub fn end_activity(&self, id: &str, dismiss_after_ms: Option<u64>) -> crate::Result<bool> {
        if self.activities.running.lock().unwrap().remove(id).is_none() {
            return Ok(false);
        }
        self.activities.ts.lock().unwrap().remove(id);
        let label = activity_window_label(id);
        let on_island = self.activities.island.lock().unwrap().contains(id);
        match dismiss_after_ms.filter(|ms| *ms > 0) {
            None if on_island => {
                self.activities.island.lock().unwrap().remove(id);
                self.island_refresh()?;
                Ok(true)
            }
            None => {
                self.activities.notifier.close(id);
                self.close_widget_window(&label)
            }
            Some(ms) => {
                let app = self.app.clone();
                let id = id.to_string();
                let clock = self.clock.clone();
                std::thread::spawn(move || {
                    clock.sleep(std::time::Duration::from_millis(ms));
                    // Started again during the delay: the window belongs to the new run.
                    if app
                        .try_state::<Widget<R>>()
                        .is_some_and(|w| w.activities.running.lock().unwrap().contains_key(&id))
                    {
                        return;
                    }
                    if let Some(w) = app.try_state::<Widget<R>>() {
                        w.activities.notifier.close(&id);
                        if on_island {
                            w.activities.island.lock().unwrap().remove(&id);
                            if let Err(e) = w.island_refresh() {
                                log::warn!("widgets: activity island: {e}");
                            }
                            return;
                        }
                    }
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        if let Some(w) = handle.get_webview_window(&label) {
                            let _ = w.close();
                        }
                    });
                });
                Ok(true)
            }
        }
    }

    /// Live Updates promotion is an Android gate; desktop activities need no permission.
    pub fn can_promote_activities(&self) -> crate::Result<bool> {
        Ok(true)
    }

    pub fn open_activity_promotion_settings(&self) -> crate::Result<bool> {
        Ok(false)
    }

    /// Push-to-start is an ActivityKit (iOS) feature.
    pub fn activity_push_to_start_token(&self) -> crate::Result<Option<String>> {
        Ok(None)
    }

    pub fn list_activities(&self) -> crate::Result<Vec<String>> {
        let mut ids: Vec<String> = self
            .activities
            .running
            .lock()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        ids.sort();
        Ok(ids)
    }

    pub(crate) fn write_activity(
        &self,
        content: &crate::models::ActivityContent,
        group: &str,
    ) -> crate::Result<()> {
        let widget_id = crate::models::activity_widget_id(&content.id);
        // Before the config: its push makes the window read `staleAt` again.
        let stale = content.stale_at.map(|t| t.to_string()).unwrap_or_default();
        self.set_items(&crate::store::stale_key(&widget_id), &stale, group)?;
        let layout = content.effective_layout();
        let cfg = WidgetConfig {
            small: Some(layout.clone()),
            medium: Some(layout),
            ..Default::default()
        };
        self.set_widget_config(
            &cfg,
            group,
            &crate::models::activity_widget_id(&content.id),
            true,
        )?;
        Ok(())
    }

    /// Bring the island window in line with [`Self::island`]: open it, resize / move it
    /// to the current shapes and send the page the new view (`activity-island`), or close
    /// it when no activity is left.
    pub(crate) fn island_refresh(&self) -> crate::Result<()> {
        let screen = self
            .on_main(super::island::screen)
            .flatten()
            .unwrap_or(super::island::Screen::FALLBACK);
        let (layout, view, group) = {
            let isl = self.activities.island.lock().unwrap();
            if isl.is_empty() {
                drop(isl);
                // The page (and the app) learn the island is gone, as `activity_island` says.
                let _ = self
                    .app
                    .emit("activity-island", None::<super::island::View>);
                return self.close_widget_window(super::island::LABEL).map(|_| ());
            }
            (isl.layout(&screen), isl.view(&screen), isl.front_group())
        };
        // Before the early return: the poller ends with the last activity, and a new one
        // can arrive while the old window still exists (a quick switch).
        let start_poller =
            !std::mem::replace(&mut self.activities.island.lock().unwrap().polling, true);
        if start_poller {
            let app = self.app.clone();
            std::thread::spawn(move || Self::island_hover_poller(app));
        }
        if let Some(win) = self.app.get_webview_window(super::island::LABEL) {
            super::island::place(&win, layout.window);
            // Global: the page listens with target `Any`, which `emit_to(label)` skips.
            let _ = self.app.emit("activity-island", &view);
            return Ok(());
        }
        let r = layout.window;
        self.create_widget_window(WidgetWindowConfig {
            label: super::island::LABEL.into(),
            url: None,
            width: r.w,
            height: r.h,
            x: Some(r.x),
            y: Some(r.y),
            always_on_top: true,
            skip_taskbar: true,
            focusable: Some(false),
            all_workspaces: Some(true),
            shadow: Some(false),
            group,
            widget_id: Some(super::island::WIDGET_ID.into()),
            size: Some("medium".into()),
            remember_position: Some(false),
            ..Default::default()
        })
        .map(|_| ())
    }

    /// Hover from the cursor position: a webview in an inactive app gets no mouse-enter
    /// on macOS (WKWebView tracks only in the key window), so the host samples the global
    /// cursor every 80 ms while the island exists. Ends with the last activity.
    pub(crate) fn island_hover_poller(app: AppHandle<R>) {
        let mut outside = 0;
        loop {
            let Some(clock) = app.try_state::<Widget<R>>().map(|w| w.clock.clone()) else {
                return;
            };
            clock.sleep(crate::clock::HOVER_TICK);
            let Some(w) = app.try_state::<Widget<R>>() else {
                return;
            };
            let expanded = {
                let mut isl = w.activities.island.lock().unwrap();
                if isl.is_empty() {
                    isl.polling = false;
                    return;
                }
                isl.expanded
            };
            let Some(win) = app.get_webview_window(super::island::LABEL) else {
                continue;
            };
            let cursor = match &w.cursor {
                Some(c) => c.cursor(),
                None => app.cursor_position().ok().map(|p| (p.x, p.y)),
            };
            // No global cursor (Wayland): the page's own hover / click handles it.
            let (Some((x, y)), Ok(pos), Ok(size)) =
                (cursor, win.outer_position(), win.outer_size())
            else {
                continue;
            };
            let inside = x >= pos.x as f64
                && y >= pos.y as f64
                && x < pos.x as f64 + size.width as f64
                && y < pos.y as f64 + size.height as f64;
            let r = match super::island::hover_step(inside, expanded, &mut outside) {
                super::island::Hover::Nothing => Ok(None),
                super::island::Hover::Expand => w.activity_island(Some(true), None),
                super::island::Hover::AskCollapse => {
                    let screen = w
                        .on_main(super::island::screen)
                        .flatten()
                        .unwrap_or(super::island::Screen::FALLBACK);
                    let mut view = w.activities.island.lock().unwrap().view(&screen);
                    view.expanded = false;
                    let _ = app.emit("activity-island", &view);
                    Ok(None)
                }
                super::island::Hover::Collapse => w.activity_island(Some(false), None),
            };
            if let Err(e) = r {
                log::debug!("widgets: island hover: {e}");
            }
        }
    }

    /// Island page → host: expand / collapse (hover, click) or bring a minimal activity to
    /// the pill. Returns what the island shows (`None` without an island).
    pub fn activity_island(
        &self,
        expanded: Option<bool>,
        focus: Option<&str>,
    ) -> crate::Result<Option<serde_json::Value>> {
        let changed = {
            let mut isl = self.activities.island.lock().unwrap();
            if isl.is_empty() {
                return Ok(None);
            }
            let mut changed = focus.is_some_and(|id| isl.focus(id));
            if let Some(e) = expanded.filter(|e| *e != isl.expanded) {
                isl.expanded = e;
                changed = true;
            }
            changed
        };
        if changed {
            self.island_refresh()?;
        }
        let screen = self
            .on_main(super::island::screen)
            .flatten()
            .unwrap_or(super::island::Screen::FALLBACK);
        let view = self.activities.island.lock().unwrap().view(&screen);
        Ok(Some(serde_json::to_value(view)?))
    }

    /// Top-right corner of the primary monitor, below the menu bar, stacked per activity.
    pub(crate) fn activity_origin(&self) -> (Option<f64>, Option<f64>) {
        let Some(m) = super::island::primary_monitor(&self.app) else {
            return (None, None);
        };
        // Work area: below the macOS menu bar, clear of the Windows taskbar / Linux panels,
        // and offset by the monitor's own position in the virtual desktop.
        let scale = m.scale_factor();
        let area = m.work_area();
        let n = self.activities.running.lock().unwrap().len();
        let (x, y) = activity_slot(
            area.position.x as f64 / scale,
            area.position.y as f64 / scale,
            area.size.width as f64 / scale,
            n,
        );
        (Some(x), Some(y))
    }
}
