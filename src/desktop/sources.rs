//! Host-registered data sources (eww `defpoll` / `deflisten`), Rust API only: a closure
//! polled on an interval, or a channel / iterator, feeding `set_widget_data`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{Manager, Runtime};

use super::Widget;
use crate::schedule::JobKey;

impl<R: Runtime> Widget<R> {
    /// `setWidgetData` from Rust: store `data` for `{{data.…}}`, push it to open widget
    /// windows and reload native widgets, like the `setWidgetData` command. Unchanged data
    /// stores and reloads nothing (`Ok(false)`); open windows still get the push.
    /// `group: None` uses the configured default group.
    pub fn set_widget_data(
        &self,
        widget_id: &str,
        data: &serde_json::Value,
        instance: Option<&str>,
        group: Option<&str>,
    ) -> crate::Result<bool> {
        let group = self.resolve_group(group)?;
        crate::write::set_widget_data(self, &group, widget_id, instance, data, false)
    }

    /// Call `poll` every `interval` (first call right away) and store the result as the
    /// widget's data (default group). Registering a widget id again replaces its source.
    ///
    /// ```no_run
    /// # fn f<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    /// use tauri_plugin_widgets::WidgetExt;
    /// app.widget().register_poll_source("cpu", std::time::Duration::from_secs(2), || {
    ///     serde_json::json!({ "load": 0.42 })
    /// });
    /// # }
    /// ```
    pub fn register_poll_source<F>(&self, widget_id: &str, interval: Duration, poll: F)
    where
        F: FnMut() -> serde_json::Value + Send + 'static,
    {
        let interval = interval.max(Duration::from_millis(100));
        let gen = self.new_source(widget_id);
        let poll: PollFn = Arc::new(Mutex::new(poll));
        self.schedule_poll(widget_id.to_string(), gen, interval, poll, self.now_ms());
    }

    /// The next call of poll source `id` at `due`, while generation `gen` is its live one.
    fn schedule_poll(&self, id: String, gen: u64, interval: Duration, poll: PollFn, due: u64) {
        self.sched.at(
            JobKey::PollSource(id.clone()),
            due,
            Box::new(move |app| {
                let Some(w) = app.try_state::<Widget<R>>() else {
                    return;
                };
                if w.sources.lock().unwrap().get(&id) != Some(&gen) {
                    return;
                }
                let v = (poll.lock().unwrap_or_else(|e| e.into_inner()))();
                if let Err(e) = w.set_widget_data(&id, &v, None, None) {
                    log::warn!("widgets: data source {id}: {e}");
                }
                let next = w.now_ms().saturating_add(interval.as_millis() as u64);
                w.schedule_poll(id, gen, interval, poll, next);
            }),
        );
    }

    /// Store every value `values` yields (a `std::sync::mpsc::Receiver`, any blocking
    /// iterator) as the widget's data until it ends or the source is replaced.
    pub fn register_listen_source<I>(&self, widget_id: &str, values: I)
    where
        I: IntoIterator<Item = serde_json::Value>,
        I::IntoIter: Send + 'static,
    {
        let iter = values.into_iter();
        self.spawn_source(widget_id, move |alive, push| {
            for v in iter {
                if !alive() {
                    break;
                }
                push(v);
            }
        });
    }

    /// Stop a poll / listen source. A listen source stops at its next value.
    pub fn unregister_source(&self, widget_id: &str) -> bool {
        self.sched
            .cancel(&JobKey::PollSource(widget_id.to_string()));
        self.sources.lock().unwrap().remove(widget_id).is_some()
    }

    /// Make a new source the live one of `widget_id` (the old one stops) and return its
    /// generation.
    fn new_source(&self, widget_id: &str) -> u64 {
        // Never reused, so a stopped source cannot mistake a newer one for its own.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let gen = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.sched
            .cancel(&JobKey::PollSource(widget_id.to_string()));
        self.sources
            .lock()
            .unwrap()
            .insert(widget_id.to_string(), gen);
        gen
    }

    fn spawn_source<B>(&self, widget_id: &str, body: B)
    where
        B: FnOnce(&dyn Fn() -> bool, &dyn Fn(serde_json::Value)) + Send + 'static,
    {
        let gen = self.new_source(widget_id);
        let app = self.app.clone();
        let id = widget_id.to_string();
        std::thread::spawn(move || {
            let alive = || {
                app.try_state::<Widget<R>>()
                    .is_some_and(|w| w.sources.lock().unwrap().get(&id) == Some(&gen))
            };
            let push = |v: serde_json::Value| {
                if let Some(w) = app.try_state::<Widget<R>>() {
                    if let Err(e) = w.set_widget_data(&id, &v, None, None) {
                        log::warn!("widgets: data source {id}: {e}");
                    }
                }
            };
            body(&alive, &push);
            if let Some(w) = app.try_state::<Widget<R>>() {
                let mut s = w.sources.lock().unwrap();
                if s.get(&id) == Some(&gen) {
                    s.remove(&id);
                }
            }
        });
    }
}

type PollFn = Arc<Mutex<dyn FnMut() -> serde_json::Value + Send>>;
