//! Host-side `source` fetch for desktop widget windows and the Widgets Board (ADR 0008 §4,
//! §5). The webview never fetches, so a `{{secret.…}}` header value never reaches page
//! JavaScript: the host fills it, sends the request, stores the response as
//! `fetched:{widgetId[#instance]}` and pushes it (`widget-data-push {fetched}`).
//!
//! [`SourceFetcher`] owns, per placement, which surfaces show it, the request it last sent
//! (unfilled: no secrets), the last attempt and a generation: only the newest attempt's
//! response is stored, and only it schedules the next fetch (`JobKey::Fetch`). Generations
//! come from one counter per app, so a placement shown again never reuses one.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use tauri::{Manager, Runtime};

use super::Widget;
use crate::schedule::JobKey;
use crate::secrets::Filled;
use crate::store;

/// A refresh within this long after the last attempt of a placement does nothing.
pub(crate) const REFRESH_THROTTLE_MS: u64 = 60_000;
/// Label of a Widgets Board card among a slot's surfaces.
#[cfg(target_os = "windows")]
pub(crate) const BOARD_LABEL: &str = "\u{0}board";

/// `(group, widgetId, instance)`.
type Key = (String, String, Option<String>);

#[derive(Default)]
struct Slot {
    /// Window labels (and [`BOARD_LABEL`]) showing this placement.
    labels: BTreeSet<String>,
    /// The last request sent, unfilled: a changed `source` is due at once.
    request: String,
    /// Last attempt (monotonic ms, `Widget::mono_ms`).
    attempt: Option<u64>,
    /// This attempt's generation (unique per app); a response of an older one is dropped.
    gen: u64,
}

/// Per-placement fetch state (one per `Widget`).
#[derive(Default)]
pub(crate) struct SourceFetcher {
    slots: Mutex<HashMap<Key, Slot>>,
    /// Last generation handed out (never restarts, even when a slot goes).
    gens: AtomicU64,
}

/// What a fetch request did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    Started,
    NotDue,
    Throttled,
    NoSource,
    SecretMissing,
    SecretHostNotAllowed,
}

impl Start {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Start::Started => "started",
            Start::NotDue => "not-due",
            Start::Throttled => "throttled",
            Start::NoSource => "no-source",
            Start::SecretMissing => "secret-missing",
            Start::SecretHostNotAllowed => crate::secrets::SECRET_HOST_NOT_ALLOWED,
        }
    }
}

/// Device locale for `{{locale}}`: `LC_ALL` / `LC_MESSAGES` / `LANG` (developer override
/// everywhere), else the Windows user locale.
pub(super) fn host_locale() -> String {
    #[cfg(target_os = "windows")]
    return super::windows_locale();
    #[cfg(not(target_os = "windows"))]
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .map(|v| v.split('.').next().unwrap_or_default().to_string())
        .unwrap_or_default()
}

impl<R: Runtime> Widget<R> {
    /// Surface `label` shows the placement: fetch when due.
    pub(crate) fn source_shown(
        &self,
        label: &str,
        group: &str,
        widget_id: &str,
        instance: Option<&str>,
    ) -> Start {
        let key: Key = (group.into(), widget_id.into(), instance.map(String::from));
        self.fetcher
            .slots
            .lock()
            .unwrap()
            .entry(key.clone())
            .or_default()
            .labels
            .insert(label.to_string());
        self.fetch_source(&key, false)
    }

    /// Window `label` is gone: placements nobody shows any more stop fetching.
    pub fn source_hidden(&self, label: &str) {
        let mut gone = Vec::new();
        self.fetcher.slots.lock().unwrap().retain(|k, s| {
            s.labels.remove(label);
            let keep = !s.labels.is_empty();
            if !keep {
                gone.push(k.clone());
            }
            keep
        });
        for (g, w, i) in gone {
            self.sched.cancel(&JobKey::Fetch(g, w, i));
        }
    }

    /// Windows: the Board shows exactly `pinned` (`(widgetId, instance)`) of `group`. Newly
    /// shown ones fetch when due; placements only the Board showed stop fetching.
    #[cfg(target_os = "windows")]
    pub(crate) fn board_shows(&self, group: &str, pinned: &BTreeSet<(String, Option<String>)>) {
        let (mut added, mut gone) = (Vec::new(), Vec::new());
        {
            let mut slots = self.fetcher.slots.lock().unwrap();
            for (id, instance) in pinned {
                let key: Key = (group.into(), id.clone(), instance.clone());
                if slots
                    .entry(key.clone())
                    .or_default()
                    .labels
                    .insert(BOARD_LABEL.into())
                {
                    added.push(key);
                }
            }
            slots.retain(|k, s| {
                if k.0 != group || pinned.contains(&(k.1.clone(), k.2.clone())) {
                    return true;
                }
                s.labels.remove(BOARD_LABEL);
                let keep = !s.labels.is_empty();
                if !keep {
                    gone.push(k.clone());
                }
                keep
            });
        }
        for (g, w, i) in gone {
            self.sched.cancel(&JobKey::Fetch(g, w, i));
        }
        for key in added {
            self.fetch_source(&key, false);
        }
    }

    /// The app exits: no placement fetches again.
    pub(crate) fn source_stop(&self) {
        self.fetcher.slots.lock().unwrap().clear();
    }

    /// A config was stored under `widget_id` (`id` or `id#instance`): its shown placements
    /// fetch when due (a changed `source` is due at once).
    pub(crate) fn source_config_changed(&self, group: &str, widget_id: &str) {
        let (id, instance) = match widget_id.split_once(store::INSTANCE_SEPARATOR) {
            Some((id, inst)) => (id, Some(inst)),
            None => (widget_id, None),
        };
        self.source_each(|(g, w, i)| {
            g == group && w == id && (instance.is_none() || i.as_deref() == instance)
        });
    }

    /// Secret `name` of `group` was stored or deleted: every shown placement whose source
    /// header names it fetches again now (not throttled: an app action, not a tap). After a
    /// delete that is a `secret-missing` push; the cache stays.
    pub(crate) fn source_secret_changed(&self, group: &str, name: &str) {
        let keys: Vec<Key> = {
            let slots = self.fetcher.slots.lock().unwrap();
            slots
                .iter()
                .filter(|((g, _, _), s)| g == group && !s.labels.is_empty())
                .map(|(k, _)| k.clone())
                .collect()
        };
        for k in keys {
            if !self
                .placement_config(&k)
                .is_some_and(|c| crate::secrets::names_secret(&c, name))
            {
                continue;
            }
            if let Some(slot) = self.fetcher.slots.lock().unwrap().get_mut(&k) {
                slot.attempt = None;
            }
            self.fetch_source(&k, false);
        }
        #[cfg(target_os = "macos")]
        self.mark_extension_source_due(group, &self.configs_naming_secret(group, name));
    }

    fn source_each(&self, matches: impl Fn(&Key) -> bool) {
        let keys: Vec<Key> = self
            .fetcher
            .slots
            .lock()
            .unwrap()
            .keys()
            .filter(|k| matches(k))
            .cloned()
            .collect();
        for k in keys {
            self.fetch_source(&k, false);
        }
    }

    /// The refresh action: fetch now unless the last attempt was under 60 s ago. Without an
    /// instance: every shown placement of the widget (a window opened without one shows its
    /// label as the placement); the widget-wide placement when none is shown. `started` when
    /// any fetch started, else the first outcome.
    pub fn refresh_widget_source(
        &self,
        group: &str,
        widget_id: &str,
        instance: Option<&str>,
    ) -> crate::Result<&'static str> {
        let mut keys: Vec<Key> = match instance {
            Some(_) => Vec::new(),
            None => self
                .fetcher
                .slots
                .lock()
                .unwrap()
                .iter()
                .filter(|((g, w, _), s)| g == group && w == widget_id && !s.labels.is_empty())
                .map(|(k, _)| k.clone())
                .collect(),
        };
        if keys.is_empty() {
            keys.push((group.into(), widget_id.into(), instance.map(String::from)));
        }
        let starts: Vec<Start> = keys.iter().map(|k| self.fetch_source(k, true)).collect();
        let start = starts
            .iter()
            .copied()
            .find(|s| *s == Start::Started)
            .unwrap_or(starts[0]);
        #[cfg(target_os = "macos")]
        if start == Start::Started {
            self.mark_extension_source_due(group, &[store::scoped_id(widget_id, instance)]);
        }
        Ok(start.as_str())
    }

    /// macOS: the WidgetKit extension keeps its own `source` cache, out of the host's reach.
    /// Stamp `source-due:{scoped_id}` for each of `scoped` (it refetches a response older
    /// than that) and reload through the write queue, so the reload runs after the stamps are
    /// on disk (ADR 0012).
    #[cfg(target_os = "macos")]
    fn mark_extension_source_due(&self, group: &str, scoped: &[String]) {
        if scoped.is_empty() {
            return;
        }
        let now = self.now_ms().to_string();
        for s in scoped {
            let key = format!("{}{s}", store::SOURCE_DUE_KEY_PREFIX);
            if let Err(e) = self.set_items(&key, &now, group) {
                log::warn!("widgets: {key} not stored: {e}");
                return;
            }
        }
        if let Ok(crate::apply::ReloadOutcome::Failed { error }) =
            self.reload(super::store::Reload::All)
        {
            log::warn!("widgets: reload after a source-due stamp failed: {error}");
        }
    }

    /// macOS: every stored config (widget or placement) whose `source` header names secret
    /// `name`, as scoped ids: the extension draws them whether a window shows them or not.
    #[cfg(target_os = "macos")]
    fn configs_naming_secret(&self, group: &str, name: &str) -> Vec<String> {
        let Ok(map) = self.read_view(group) else {
            return Vec::new();
        };
        map.iter()
            .filter_map(|(k, v)| Some((k.strip_prefix(store::CONFIG_KEY_PREFIX)?, v)))
            .filter(|(_, v)| {
                v.readable()
                    .and_then(|v| serde_json::from_str(&v).ok())
                    .is_some_and(|c| crate::secrets::names_secret(&c, name))
            })
            .map(|(id, _)| id.to_string())
            .collect()
    }

    /// The config a placement draws: its own, else the widget's.
    fn placement_config(&self, key: &Key) -> Option<serde_json::Value> {
        let (group, id, instance) = key;
        let own = instance.as_deref().and_then(|i| {
            self.get_widget_config(group, &store::scoped_id(id, Some(i)))
                .ok()
                .flatten()
        });
        let cfg = own.or_else(|| self.get_widget_config(group, id).ok().flatten())?;
        serde_json::to_value(cfg).ok()
    }

    /// `force`: the refresh action (throttled); else only when due.
    fn fetch_source(&self, key: &Key, force: bool) -> Start {
        let (group, _, instance) = key;
        let now = self.mono_ms();
        let Some(config) = self.placement_config(key) else {
            return Start::NoSource;
        };
        let locale = host_locale();
        let labels: Vec<String> = self
            .fetcher
            .slots
            .lock()
            .unwrap()
            .get(key)
            .map(|s| s.labels.iter().cloned().collect())
            .unwrap_or_default();
        let family = self.windows.family(&labels);
        let mut env = serde_json::json!({"platform": "desktop"});
        if let Some(f) = family {
            env["family"] = f.into();
        }
        let ctx = crate::resolve::ResolveContext {
            now_ms: self.now_ms(),
            locale: &locale,
            instance: instance.as_deref(),
            env: Some(&env),
            ..Default::default()
        };
        let Some(plain) = crate::resolve::source_request(&config, &ctx) else {
            return Start::NoSource;
        };
        let hosts = &self.cfg.secret_hosts;
        let filled = crate::secrets::fill_source_request(&config, &ctx, hosts, |name| {
            self.secrets.get(group, name)
        });
        let request = match filled {
            Filled::Request {
                request,
                with_secret: _,
            } => request,
            Filled::NoRequest => return Start::NoSource,
            Filled::SecretMissing | Filled::SecretHostNotAllowed => {
                // Checked below the due rule, so a stale placement reports it once per try.
                if self.source_due(key, &plain, now, force).is_err() {
                    return if force {
                        Start::Throttled
                    } else {
                        Start::NotDue
                    };
                }
                let start = if filled == Filled::SecretMissing {
                    Start::SecretMissing
                } else {
                    Start::SecretHostNotAllowed
                };
                self.emit_source(key, "sourceError", start.as_str().into());
                return start;
            }
        };
        let gen = {
            let mut slots = self.fetcher.slots.lock().unwrap();
            let slot = slots.entry(key.clone()).or_default();
            if let Err(start) = Self::due(slot, &plain, now, force) {
                return start;
            }
            slot.request = request_key(&plain);
            slot.attempt = Some(now);
            slot.gen = self.fetcher.gens.fetch_add(1, Ordering::Relaxed) + 1;
            slot.gen
        };
        let app = self.app.clone();
        let key = key.clone();
        let wait = u64::from(request.refresh_minutes) * 60_000;
        // The request blocks a pool thread, never a scheduler job or a command.
        tauri::async_runtime::spawn_blocking(move || {
            let text = http_fetch(&request);
            drop(request);
            if let Some(w) = app.try_state::<Widget<R>>() {
                w.store_fetched(&key, gen, text, wait);
            }
        });
        Start::Started
    }

    /// [`Self::due`] for a slot that may not exist yet.
    fn source_due(
        &self,
        key: &Key,
        plain: &crate::resolve::SourceRequest,
        now: u64,
        force: bool,
    ) -> Result<(), Start> {
        let mut slots = self.fetcher.slots.lock().unwrap();
        Self::due(slots.entry(key.clone()).or_default(), plain, now, force)
    }

    /// Never tried or the request changed: due. Refresh: due 60 s after the last attempt.
    /// Else due `refreshMinutes` after it.
    fn due(
        slot: &Slot,
        plain: &crate::resolve::SourceRequest,
        now: u64,
        force: bool,
    ) -> Result<(), Start> {
        let Some(at) = slot.attempt else {
            return Ok(());
        };
        if force {
            return if now.saturating_sub(at) >= REFRESH_THROTTLE_MS {
                Ok(())
            } else {
                Err(Start::Throttled)
            };
        }
        if slot.request != request_key(plain)
            || now >= at.saturating_add(u64::from(plain.refresh_minutes) * 60_000)
        {
            Ok(())
        } else {
            Err(Start::NotDue)
        }
    }

    /// A finished fetch of attempt `gen`: store and push the response, or push the error
    /// (cache kept); then the next fetch is due `wait` ms from now. A response of an older
    /// attempt (or of a placement nobody shows any more) is dropped: the generation is
    /// checked inside the store's read-modify-write (lock order: store → `slots`, held only
    /// for the check), so a newer attempt cannot store between the check and the write, and
    /// no store IO runs under `slots`.
    fn store_fetched(&self, key: &Key, gen: u64, text: Option<String>, wait: u64) {
        let (group, widget_id, instance) = key;
        let scoped = store::scoped_id(widget_id, instance.as_deref());
        let current = || {
            self.fetcher
                .slots
                .lock()
                .unwrap()
                .get(key)
                .is_some_and(|s| s.gen == gen)
        };
        let stored = match &text {
            None => current().then_some(Ok(())),
            Some(text) => {
                let k = format!("{}{scoped}", store::FETCHED_KEY_PREFIX);
                let mut live = false;
                let res = store::StoredValue::encode(text).and_then(|value| {
                    self.update_items(group, |map| {
                        live = current();
                        if !live || map.get(&k) == Some(&value) {
                            return Vec::new();
                        }
                        vec![(k.clone(), Some(value))]
                    })
                });
                (live || res.is_err()).then_some(res)
            }
        };
        let Some(stored) = stored else {
            log::debug!("widgets: stale fetch of {scoped} dropped");
            return;
        };
        // The next fetch is pending before anyone hears of this one (push, Board card).
        self.schedule_fetch(key, gen, wait);
        match (text, stored) {
            (None, _) => {
                log::warn!("widgets: source fetch failed for {scoped}");
                self.emit_source(key, "sourceError", "fetch-failed".into());
            }
            (Some(_), Err(e)) => log::warn!("widgets: store the source response of {scoped}: {e}"),
            (Some(text), Ok(())) => {
                let json = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
                self.emit_source(key, "fetched", json);
                #[cfg(target_os = "windows")]
                if let Ok(Some(cfg)) = self.get_widget_config(group, &scoped) {
                    let _ = self.write_board_card(&cfg, group, &scoped);
                }
            }
        }
    }

    /// The next fetch of a placement `wait` ms from now, while attempt `gen` is its newest
    /// and some surface shows it (one pending `Fetch` job per placement).
    fn schedule_fetch(&self, key: &Key, gen: u64, wait: u64) {
        let live = self
            .fetcher
            .slots
            .lock()
            .unwrap()
            .get(key)
            .is_some_and(|s| s.gen == gen && !s.labels.is_empty());
        if !live {
            return;
        }
        let (g, w, i) = key.clone();
        let job_key = key.clone();
        self.sched.after(
            JobKey::Fetch(g, w, i),
            std::time::Duration::from_millis(wait),
            Box::new(move |app| {
                if let Some(w) = app.try_state::<Widget<R>>() {
                    w.fetch_source(&job_key, false);
                }
            }),
        );
    }

    fn emit_source(&self, key: &Key, field: &str, value: serde_json::Value) {
        let (group, widget_id, instance) = key;
        let mut payload = serde_json::json!({
            "group": group,
            "widgetId": widget_id,
            "instance": instance,
        });
        payload[field] = value;
        self.send([crate::outbox::Outgoing::new("widget-data-push", payload)]);
    }
}

/// The unfilled request as a comparable key (header templates, no secrets).
fn request_key(r: &crate::resolve::SourceRequest) -> String {
    format!(
        "{} {} {:?} {:?} {}",
        r.method, r.url, r.headers, r.body, r.refresh_minutes
    )
}

/// GET / POST with the shared limits; `None` on any failure, a non-2xx status (a redirect
/// too: none is followed) or a body that
/// is not JSON within [`crate::resolve::MAX_SOURCE_BYTES`].
#[cfg(feature = "image-prefetch")]
fn http_fetch(req: &crate::resolve::SourceRequest) -> Option<String> {
    use std::io::Read;
    // No redirects at all: a hop is never checked against `source_url_allowed` (https, or
    // http to exactly localhost / 127.0.0.1), so a source could bounce the host to plain
    // http or a LAN address; with a secret it would replay the header elsewhere.
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(10))
        .redirects(0)
        .build();
    let mut r = agent.request(&req.method, &req.url);
    for (k, v) in &req.headers {
        r = r.set(k, v);
    }
    let resp = match &req.body {
        Some(b) => r.send_string(b),
        None => r.call(),
    }
    .ok()?;
    if !(200..300).contains(&resp.status()) {
        return None;
    }
    let mut buf = Vec::new();
    resp.into_reader()
        .take(crate::resolve::MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() > crate::resolve::MAX_SOURCE_BYTES {
        return None;
    }
    let text = String::from_utf8(buf).ok()?;
    serde_json::from_str::<serde_json::Value>(&text).ok()?;
    Some(text)
}

/// Built without a network client (`image-prefetch` off): every fetch fails.
#[cfg(not(feature = "image-prefetch"))]
fn http_fetch(_req: &crate::resolve::SourceRequest) -> Option<String> {
    None
}
