//! Running live activities (ADR 0012 §1 owner `Activities`): the island, activity
//! windows and notifications.
//!
//! One map of runs ([`Activities`]) says which activity runs where; the island keeps only
//! its presentation ([`super::island::Island`]) and the notifier only its handles. The
//! request is kept as sent: a templated one is resolved where it is drawn, at render time
//! (window: the widget renderer; island: the page, `widget-src/activity.ts`), so `env`,
//! time and locale apply. A notification cannot re-render: it is resolved at send time.

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

use super::island::{self, Island, ViewActivity};
use super::notify::Notifier;
use super::Widget;
use super::{activity_slot, activity_window_label, ACTIVITY_WINDOW_SIZE};
use crate::error::Error;
use crate::models::{activity_widget_id, ActivityContent, ActivityHandle, WidgetWindowConfig};
use crate::outbox::Outgoing;
use crate::schedule::JobKey;

/// Where a running activity is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    Island,
    Window,
    Notification,
}

/// One activity run.
#[derive(Debug, Clone)]
pub(crate) struct Running {
    pub group: String,
    /// A new run (a start of an id that does not run) gets a new number.
    pub seq: u64,
    /// Last applied `timestamp` (out-of-order guard, as iOS / Android).
    pub last_ts: Option<u64>,
    pub surface: Surface,
    /// The request as sent: a templated one is unresolved.
    pub request: ActivityContent,
    /// Ended with a delay: out of `list_activities`, still shown until its dismissal.
    pub ending: bool,
}

#[derive(Default)]
struct Runs {
    /// Oldest first (on the island the last one is the pill).
    list: Vec<Running>,
    next_seq: u64,
}

/// Running live activities (ADR 0012 §1 owner), the island presentation and the
/// notification handles.
#[derive(Default)]
pub(crate) struct Activities {
    runs: Mutex<Runs>,
    island: Mutex<Island>,
    notifier: Notifier,
}

impl Activities {
    /// The surface of `id` while it runs (not ending).
    pub(crate) fn surface(&self, id: &str) -> Option<Surface> {
        let runs = self.runs.lock().unwrap();
        runs.list
            .iter()
            .find(|r| r.request.id == id && !r.ending)
            .map(|r| r.surface)
    }

    /// Start `content` on `surface`; returns its run number. A running id is replaced in
    /// place (same run, a given `timestamp` applies); an ending or unknown one starts a new
    /// run (an ending one keeps its island place).
    pub(crate) fn start(&self, content: ActivityContent, group: &str, surface: Surface) -> u64 {
        let mut runs = self.runs.lock().unwrap();
        let at = runs.list.iter().position(|r| r.request.id == content.id);
        if let Some(r) = at.map(|i| &mut runs.list[i]).filter(|r| !r.ending) {
            r.group = group.to_string();
            r.last_ts = content.timestamp.or(r.last_ts);
            r.request = content;
            r.surface = surface;
            return r.seq;
        }
        runs.next_seq += 1;
        let run = Running {
            group: group.to_string(),
            seq: runs.next_seq,
            last_ts: content.timestamp,
            surface,
            request: content,
            ending: false,
        };
        match at {
            Some(i) => runs.list[i] = run,
            None => runs.list.push(run),
        }
        runs.next_seq
    }

    /// Replace the request of a running activity. `Err`: it does not run; `None`: older
    /// `timestamp` than the applied one, dropped.
    pub(crate) fn update(&self, content: ActivityContent) -> crate::Result<Option<Running>> {
        let mut runs = self.runs.lock().unwrap();
        let Some(r) = runs
            .list
            .iter_mut()
            .find(|r| r.request.id == content.id && !r.ending)
        else {
            return Err(Error::new(format!(
                "activity \"{}\" is not running",
                content.id
            )));
        };
        if let (Some(ts), Some(prev)) = (content.timestamp, r.last_ts) {
            if ts < prev {
                return Ok(None);
            }
        }
        r.last_ts = content.timestamp.or(r.last_ts);
        r.request = content;
        Ok(Some(r.clone()))
    }

    /// End a running activity: gone at once, or (`keep`) kept as ending until
    /// [`Self::dismiss`]. `None` when it does not run.
    pub(crate) fn end(&self, id: &str, keep: bool) -> Option<Running> {
        let mut runs = self.runs.lock().unwrap();
        let i = runs
            .list
            .iter()
            .position(|r| r.request.id == id && !r.ending)?;
        if keep {
            runs.list[i].ending = true;
            return Some(runs.list[i].clone());
        }
        Some(runs.list.remove(i))
    }

    /// Run `f` under this owner's lock while no run of `id` exists (a closing run's last
    /// step: a start that comes meanwhile waits, then writes its keys after `f`). Lock
    /// order: `runs` → store. `None` when `id` runs (started again).
    pub(crate) fn while_absent<T>(&self, id: &str, f: impl FnOnce() -> T) -> Option<T> {
        let runs = self.runs.lock().unwrap();
        if runs.list.iter().any(|r| r.request.id == id) {
            return None;
        }
        Some(f())
    }

    /// Drop the ending run `seq` of `id`; `None` when `id` started again since.
    pub(crate) fn dismiss(&self, id: &str, seq: u64) -> Option<Running> {
        let mut runs = self.runs.lock().unwrap();
        let i = runs
            .list
            .iter()
            .position(|r| r.request.id == id && r.seq == seq && r.ending)?;
        Some(runs.list.remove(i))
    }

    /// Bring an island activity to the pill.
    pub(crate) fn focus(&self, id: &str) -> bool {
        let mut runs = self.runs.lock().unwrap();
        let Some(i) = runs
            .list
            .iter()
            .position(|r| r.request.id == id && r.surface == Surface::Island)
        else {
            return false;
        };
        let r = runs.list.remove(i);
        runs.list.push(r);
        true
    }

    /// Island activities (ending ones too), newest first: the pill, then the minimal ones.
    pub(crate) fn island(&self) -> Vec<Running> {
        let runs = self.runs.lock().unwrap();
        runs.list
            .iter()
            .rev()
            .filter(|r| r.surface == Surface::Island)
            .cloned()
            .collect()
    }

    /// Ids of the running (not ending) activities, sorted.
    fn ids(&self) -> Vec<String> {
        let runs = self.runs.lock().unwrap();
        let mut ids: Vec<String> = runs
            .list
            .iter()
            .filter(|r| !r.ending)
            .map(|r| r.request.id.clone())
            .collect();
        ids.sort();
        ids
    }

    fn count(&self) -> usize {
        let runs = self.runs.lock().unwrap();
        runs.list.iter().filter(|r| !r.ending).count()
    }
}

impl<R: Runtime> Widget<R> {
    /// Desktop surface, by `plugins.widgets.activitySurface`:
    /// - `"island"` (default): a black pill at the top centre of the primary display that
    ///   wraps the notch on notched Macs and expands on hover (`island`);
    /// - `"window"`: a small always-on-top window in the top-right corner drawing the
    ///   activity layout;
    /// - `"notification"` (feature `notify`, Linux / Windows): a system notification.
    ///
    /// When no window can open, a system notification instead (feature `notify`).
    pub fn start_activity(
        &self,
        content: ActivityContent,
        group: &str,
    ) -> crate::Result<ActivityHandle> {
        let id = content.id.clone();
        let template = self.activity_template(&content, group)?;
        self.write_activity(&content, template.as_ref(), group)?;
        // A start during a delayed dismissal is a new run: the old one's timer goes.
        self.sched.cancel(&JobKey::DismissActivity(id.clone()));
        let handle = ActivityHandle {
            id: id.clone(),
            surface: "desktop".into(),
            push_token: None,
        };
        let notified = ActivityHandle {
            surface: "notification".into(),
            ..handle.clone()
        };
        // Already running: in place on its surface (a window redraws from the config push).
        if let Some(surface) = self.activities.surface(&id) {
            self.activities.start(content.clone(), group, surface);
            return match surface {
                Surface::Island => self.island_refresh().map(|_| handle),
                Surface::Notification => self.notify_activity(&content, group).map(|_| notified),
                Surface::Window => Ok(handle),
            };
        }
        let surface = self.cfg.activity_surface.as_deref().unwrap_or("island");
        if surface == "notification" && Notifier::AVAILABLE {
            match self.notify_activity(&content, group) {
                Ok(()) => {
                    self.activities.start(content, group, Surface::Notification);
                    return Ok(notified);
                }
                Err(e) => log::warn!("widgets: activity notification failed ({e}); using a window"),
            }
        }
        if surface != "window" && surface != "notification" {
            self.activities
                .start(content.clone(), group, Surface::Island);
            return match self.island_refresh() {
                Ok(()) => Ok(handle),
                Err(e) => {
                    self.activities.end(&id, false);
                    if !Notifier::AVAILABLE {
                        return Err(e);
                    }
                    log::warn!("widgets: activity island failed ({e}); using a notification");
                    self.notify_activity(&content, group)?;
                    self.activities.start(content, group, Surface::Notification);
                    Ok(notified)
                }
            };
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
            widget_id: Some(activity_widget_id(&id)),
            size: Some("medium".into()),
            // Stacked by `activity_origin`, not where a previous run was dragged.
            remember_position: Some(false),
            ..Default::default()
        });
        let (handle, surface) = match opened {
            Ok(_) => (handle, Surface::Window),
            // No window possible (headless session, …): fall back to a notification.
            Err(e) if Notifier::AVAILABLE => {
                log::warn!("widgets: activity window failed ({e}); using a notification");
                self.notify_activity(&content, group)?;
                (notified, Surface::Notification)
            }
            Err(e) => return Err(e),
        };
        self.activities.start(content, group, surface);
        Ok(handle)
    }

    pub fn update_activity(&self, content: ActivityContent, group: &str) -> crate::Result<bool> {
        let template = self.activity_template(&content, group)?;
        // Out of order: an update older than the last applied one is dropped (`false`).
        let Some(run) = self.activities.update(content.clone())? else {
            return Ok(false);
        };
        // Cheap on macOS too: the store write is queued (see `PersistQueue`).
        self.write_activity(&content, template.as_ref(), group)?;
        match run.surface {
            Surface::Notification => self.notify_activity(&content, group)?,
            Surface::Island => self.island_refresh()?,
            Surface::Window => {}
        }
        Ok(true)
    }

    /// The stored template of a templated request (`None` without one); errors when it is
    /// not registered.
    pub(crate) fn activity_template(
        &self,
        content: &ActivityContent,
        group: &str,
    ) -> crate::Result<Option<serde_json::Value>> {
        crate::models::activity_template(content, |k| self.get_items(k, group).ok().flatten())
    }

    /// Show or replace the notification of `content`, resolved now: a notification cannot
    /// re-render, so its template is filled with the host's time, locale and `env` here.
    fn notify_activity(&self, content: &ActivityContent, group: &str) -> crate::Result<()> {
        let now = self.now_ms();
        let env = serde_json::json!({ "isStale": content.stale_at.is_some_and(|t| now >= t) });
        let locale = super::fetch::host_locale();
        let ctx = crate::resolve::ResolveContext {
            now_ms: now,
            locale: &locale,
            env: Some(&env),
            ..Default::default()
        };
        // One read for every key the template looks up (Windows: each read of the file just
        // written waits for its on-access scan).
        let view = self.read_view(group).unwrap_or_default();
        let resolved = crate::models::resolve_activity_with(
            content.clone(),
            |k| crate::store::read_value(&view, k).map(|v| v.into_owned()),
            &ctx,
        )?
        .filled();
        let config = self.app.config();
        let app_name = if cfg!(target_os = "windows") {
            // Toast AppUserModelID.
            config.identifier.as_str()
        } else {
            config.product_name.as_deref().unwrap_or(&config.identifier)
        };
        self.activities.notifier.show(app_name, &resolved)
    }

    pub fn end_activity(&self, id: &str, dismiss_after_ms: Option<u64>) -> crate::Result<bool> {
        let delay = dismiss_after_ms.filter(|ms| *ms > 0);
        let Some(run) = self.activities.end(id, delay.is_some()) else {
            return Ok(false);
        };
        let Some(ms) = delay else {
            return self.close_activity(&run);
        };
        let (id, seq) = (id.to_string(), run.seq);
        self.sched.after(
            JobKey::DismissActivity(id.clone()),
            Duration::from_millis(ms),
            Box::new(move |app: &AppHandle<R>| {
                let Some(w) = app.try_state::<Widget<R>>() else {
                    return;
                };
                // Started again during the delay: the surface belongs to the new run.
                if let Some(run) = w.activities.dismiss(&id, seq) {
                    if let Err(e) = w.close_activity(&run) {
                        log::warn!("widgets: activity dismissal: {e}");
                    }
                }
            }),
        );
        Ok(true)
    }

    /// Take an ended run off its surface, then delete its store keys (`config:`, `data:`,
    /// `stale:` of `activity.<id>`, one delta). A run of the same id started meanwhile (a
    /// restart, a listener of the surface's close) keeps its window and its keys: the
    /// delete happens under the owner's lock, only while no run of `id` exists; its
    /// `widget-update` goes out after.
    fn close_activity(&self, run: &Running) -> crate::Result<bool> {
        let id = &run.request.id;
        let closed = match run.surface {
            Surface::Island => self.island_refresh().map(|_| true),
            Surface::Window | Surface::Notification if self.activities.surface(id).is_none() => {
                self.activities.notifier.close(id);
                self.close_widget_window(&activity_window_label(id))
            }
            Surface::Window | Surface::Notification => Ok(false),
        };
        let wid = activity_widget_id(id);
        let keys = [
            crate::store::config_key(&wid),
            crate::store::data_key(&wid, None),
            crate::store::stale_key(&wid),
        ];
        let delta = keys.into_iter().map(|k| (k, None)).collect();
        self.outbox
            .hold(&self.app, || {
                self.activities
                    .while_absent(id, || self.write_delta(&run.group, delta))
            })
            .transpose()?;
        closed
    }

    /// Live Updates promotion is an Android gate; desktop activities need no permission.
    pub fn can_promote_activities(&self) -> crate::Result<bool> {
        Ok(true)
    }

    /// Desktop activities are plugin windows: nothing to grant.
    pub fn activity_permission(
        &self,
        _request: bool,
    ) -> crate::Result<tauri::plugin::PermissionState> {
        Ok(tauri::plugin::PermissionState::Granted)
    }

    pub fn open_activity_promotion_settings(&self) -> crate::Result<bool> {
        Ok(false)
    }

    /// Push-to-start is an ActivityKit (iOS) feature.
    pub fn activity_push_to_start_token(&self) -> crate::Result<Option<String>> {
        Ok(None)
    }

    pub fn list_activities(&self) -> crate::Result<Vec<String>> {
        Ok(self.activities.ids())
    }

    /// The store keys a renderer reads for `activity.<id>`: `stale:` (its `env.isStale`),
    /// `data:` (the request's `data`) and the config ([`crate::models::activity_config`]:
    /// a template's layout unresolved, so the window resolves it at render time).
    fn write_activity(
        &self,
        content: &ActivityContent,
        template: Option<&serde_json::Value>,
        group: &str,
    ) -> crate::Result<()> {
        let widget_id = activity_widget_id(&content.id);
        // Before the config: its push makes the window read `staleAt` and `data` again.
        let stale = content.stale_at.map(|t| t.to_string()).unwrap_or_default();
        let data = content
            .data
            .as_ref()
            .map(|d| d.to_string())
            .unwrap_or_default();
        self.set_items_many(
            &[
                (crate::store::stale_key(&widget_id), stale),
                (crate::store::data_key(&widget_id, None), data),
            ],
            group,
        )?;
        let cfg = crate::models::activity_config(content, template)?;
        self.set_widget_config(&cfg, group, &widget_id, true)?;
        Ok(())
    }

    /// What the island shows now: its presentation, the island activities with their
    /// stored templates (read with no lock held), the geometry for this screen.
    fn island_state(&self) -> (island::Screen, Vec<Running>, Vec<ViewActivity>) {
        let screen = self
            .on_main(island::screen)
            .flatten()
            .unwrap_or(island::Screen::FALLBACK);
        let runs = self.activities.island();
        let views = runs
            .iter()
            .map(|r| ViewActivity {
                id: r.request.id.clone(),
                group: r.group.clone(),
                widget_id: activity_widget_id(&r.request.id),
                request: r.request.clone(),
                template: self.activity_template(&r.request, &r.group).ok().flatten(),
            })
            .collect();
        (screen, runs, views)
    }

    /// Bring the island window in line with [`Activities::island`]: open it, resize / move
    /// it to the current shapes and send the page the new view (`activity-island`), or
    /// close it when no activity is left.
    fn island_refresh(&self) -> crate::Result<()> {
        let (screen, runs, views) = self.island_state();
        let Some(front) = runs.first() else {
            {
                let mut isl = self.activities.island.lock().unwrap();
                isl.reset();
                isl.polling = false;
            }
            self.sched.cancel(&JobKey::Hover);
            // The page (and the app) learn the island is gone, as `activity_island` says.
            self.send([Outgoing::new("activity-island", None::<island::View>)]);
            return self.close_widget_window(island::LABEL).map(|_| ());
        };
        let (layout, view, start_poll) = {
            let mut isl = self.activities.island.lock().unwrap();
            let start = !std::mem::replace(&mut isl.polling, true);
            if start {
                isl.outside = 0;
            }
            (
                isl.layout(&screen, runs.len()),
                isl.view(&screen, views),
                start,
            )
        };
        // Before the early return: a new activity can arrive while the old window still
        // exists (a quick switch).
        if start_poll {
            self.schedule_hover();
        }
        if let Some(win) = self.app.get_webview_window(island::LABEL) {
            island::place(&win, layout.window);
            // Global: the page listens with target `Any`, which `emit_to(label)` skips.
            self.send([Outgoing::new("activity-island", &view)]);
            return Ok(());
        }
        let r = layout.window;
        self.create_widget_window(WidgetWindowConfig {
            label: island::LABEL.into(),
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
            group: Some(front.group.clone()),
            widget_id: Some(island::WIDGET_ID.into()),
            size: Some("medium".into()),
            remember_position: Some(false),
            ..Default::default()
        })
        .map(|_| ())
    }

    /// The next hover sample, [`crate::clock::HOVER_TICK`] from now.
    fn schedule_hover(&self) {
        self.sched.after(
            JobKey::Hover,
            crate::clock::HOVER_TICK,
            Box::new(|app: &AppHandle<R>| {
                if let Some(w) = app.try_state::<Widget<R>>() {
                    w.hover_sample();
                }
            }),
        );
    }

    /// Hover from the cursor position: a webview in an inactive app gets no mouse-enter
    /// on macOS (WKWebView tracks only in the key window), so the host samples the global
    /// cursor every [`crate::clock::HOVER_TICK`] while the island exists (a job that
    /// schedules the next one; the island's close cancels it).
    fn hover_sample(&self) {
        let expanded = {
            let isl = self.activities.island.lock().unwrap();
            if !isl.polling {
                return;
            }
            isl.expanded
        };
        self.schedule_hover();
        let Some(win) = self.app.get_webview_window(island::LABEL) else {
            return;
        };
        let cursor = match &self.cursor {
            Some(c) => c.cursor(),
            None => self.app.cursor_position().ok().map(|p| (p.x, p.y)),
        };
        // No global cursor (Wayland): the page's own hover / click handles it.
        let (Some((x, y)), Ok(pos), Ok(size)) = (cursor, win.outer_position(), win.outer_size())
        else {
            return;
        };
        let inside = x >= pos.x as f64
            && y >= pos.y as f64
            && x < pos.x as f64 + size.width as f64
            && y < pos.y as f64 + size.height as f64;
        let step = {
            let mut isl = self.activities.island.lock().unwrap();
            island::hover_step(inside, expanded, &mut isl.outside)
        };
        let r = match step {
            island::Hover::Nothing => Ok(None),
            island::Hover::Expand => self.activity_island(Some(true), None, None),
            island::Hover::AskCollapse => {
                let mut view = self.island_view();
                view.expanded = false;
                self.send([Outgoing::new("activity-island", &view)]);
                Ok(None)
            }
            island::Hover::Collapse => self.activity_island(Some(false), None, None),
        };
        if let Err(e) = r {
            log::debug!("widgets: island hover: {e}");
        }
    }

    fn island_view(&self) -> island::View {
        let (screen, _, views) = self.island_state();
        self.activities.island.lock().unwrap().view(&screen, views)
    }

    /// Island page → host: expand / collapse (hover, click), bring a minimal activity to
    /// the pill, or fit the expanded pill to the height its content needs
    /// (`expanded_height`, band included). Returns what the island shows (`None` without
    /// an island).
    pub fn activity_island(
        &self,
        expanded: Option<bool>,
        focus: Option<&str>,
        expanded_height: Option<f64>,
    ) -> crate::Result<Option<serde_json::Value>> {
        if self.activities.island().is_empty() {
            return Ok(None);
        }
        let mut changed = focus.is_some_and(|id| self.activities.focus(id));
        let screen = expanded_height.map(|_| self.island_state().0);
        {
            let mut isl = self.activities.island.lock().unwrap();
            if let (Some(h), Some(s)) = (expanded_height, &screen) {
                // A collapsed pill keeps its size: the new body shows at the next expand.
                changed |= isl.fit_body(s, h) && isl.expanded;
            }
            if let Some(e) = expanded.filter(|e| *e != isl.expanded) {
                isl.expanded = e;
                changed = true;
            }
        }
        if changed {
            self.island_refresh()?;
        }
        Ok(Some(serde_json::to_value(self.island_view())?))
    }

    /// Top-right corner of the primary monitor, below the menu bar, stacked per activity.
    fn activity_origin(&self) -> (Option<f64>, Option<f64>) {
        let Some(m) = island::primary_monitor(&self.app) else {
            return (None, None);
        };
        // Work area: below the macOS menu bar, clear of the Windows taskbar / Linux panels,
        // and offset by the monitor's own position in the virtual desktop.
        let scale = m.scale_factor();
        let area = m.work_area();
        let (x, y) = activity_slot(
            area.position.x as f64 / scale,
            area.position.y as f64 / scale,
            area.size.width as f64 / scale,
            self.activities.count(),
        );
        (Some(x), Some(y))
    }
}
