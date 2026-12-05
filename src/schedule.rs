//! The scheduler (ADR 0012 §3): every timer of the plugin is a keyed job on the app's
//! [`Clock`], on its monotonic time (a wall clock set back stalls nothing). One pending job per key (a new one replaces it), so a rebuild that happens
//! three times leaves one timer, not three. Jobs run with no lock held; they never block on
//! IO (a fetch job starts its request on a blocking task). `Mode::Thread`: one thread runs
//! the jobs as they fall due. `Mode::Manual` (tests): nothing runs until
//! [`Scheduler::run_due`], which a test calls after it moves the virtual clock.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use tauri::{AppHandle, Runtime};

use crate::clock::Clock;

/// What a job is for. A job of the same key replaces the pending one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
// Mobile schedules only the tap poll and the gate fallback; the rest is desktop's.
#[cfg_attr(mobile, allow(dead_code))]
pub enum JobKey {
    /// Next `source` fetch of a placement: group, widget, instance.
    Fetch(String, String, Option<String>),
    /// Next Widgets Board rebuild of a widget (scoped id).
    #[cfg(target_os = "windows")]
    BoardCard(String),
    /// Fetch of a remote image a stored config waits for (URL; ADR 0012 §2).
    ImageFetch(String),
    /// Next call of a Rust poll source (widget id).
    PollSource(String),
    /// Remembered window positions to disk (debounced).
    SavePositions,
    /// Delayed dismissal of an ended activity (activity id).
    DismissActivity(String),
    /// Island hover sample.
    Hover,
    /// macOS / Windows tap poll.
    TapPoll,
    /// Listener gate fallback drain.
    GateFallback,
    /// `restoreWindowsOnStart`: reopen the windows open at the last quit.
    RestoreWindows,
}

pub(crate) type Job<R> = Box<dyn FnOnce(&AppHandle<R>) + Send>;

/// How jobs run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// One background thread runs every job when it falls due (an app).
    Thread,
    /// Jobs run only in [`Scheduler::run_due`] (tests, on a virtual clock).
    Manual,
}

pub(crate) struct Scheduler<R: Runtime> {
    inner: Arc<Inner<R>>,
}

struct Inner<R: Runtime> {
    clock: Arc<dyn Clock>,
    mode: Mode,
    state: Mutex<State<R>>,
    changed: Condvar,
}

struct State<R: Runtime> {
    /// key → (due ms, order of scheduling, job).
    jobs: HashMap<JobKey, (u64, u64, Job<R>)>,
    seq: u64,
    started: bool,
    stopped: bool,
}

#[cfg_attr(mobile, allow(dead_code))] // `after`, `cancel`, `pending`, `stop`: desktop only
impl<R: Runtime> Scheduler<R> {
    pub fn new(clock: Arc<dyn Clock>, mode: Mode) -> Self {
        Scheduler {
            inner: Arc::new(Inner {
                clock,
                mode,
                state: Mutex::new(State {
                    jobs: HashMap::new(),
                    seq: 0,
                    started: false,
                    stopped: false,
                }),
                changed: Condvar::new(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State<R>> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `Mode::Thread`: start the thread that runs jobs for `app` (once). `Mode::Manual`:
    /// nothing.
    pub fn start(&self, app: &AppHandle<R>) {
        if self.inner.mode != Mode::Thread {
            return;
        }
        {
            let mut st = self.state();
            if st.started || st.stopped {
                return;
            }
            st.started = true;
        }
        let sched = Scheduler {
            inner: self.inner.clone(),
        };
        let app = app.clone();
        std::thread::Builder::new()
            .name("widgets-scheduler".into())
            .spawn(move || sched.thread_loop(&app))
            .expect("spawn the widgets scheduler thread");
    }

    fn thread_loop(&self, app: &AppHandle<R>) {
        let mut st = self.state();
        loop {
            if st.stopped {
                return;
            }
            let now = self.inner.clock.mono_ms();
            match st.jobs.values().map(|(due, _, _)| *due).min() {
                None => {
                    st = self
                        .inner
                        .changed
                        .wait(st)
                        .unwrap_or_else(|e| e.into_inner())
                }
                Some(due) if due <= now => {
                    drop(st);
                    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        self.run_due(app)
                    }));
                    if ran.is_err() {
                        log::error!("widgets: a scheduled job panicked");
                    }
                    st = self.state();
                }
                Some(due) => {
                    let wait = Duration::from_millis(due - now);
                    st = self
                        .inner
                        .changed
                        .wait_timeout(st, wait)
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
            }
        }
    }

    /// Run `job` at `due_ms` on the clock's monotonic time ([`Clock::mono_ms`]); replaces
    /// a pending job of the same key. After [`Self::stop`] nothing is scheduled.
    pub fn at(&self, key: JobKey, due_ms: u64, job: Job<R>) {
        let old = {
            let mut st = self.state();
            if st.stopped {
                return;
            }
            st.seq += 1;
            let seq = st.seq;
            st.jobs.insert(key, (due_ms, seq, job))
        };
        drop(old);
        self.inner.changed.notify_all();
    }

    /// [`Self::at`] `d` from now.
    pub fn after(&self, key: JobKey, d: Duration, job: Job<R>) {
        let due = self
            .inner
            .clock
            .mono_ms()
            .saturating_add(d.as_millis() as u64);
        self.at(key, due, job);
    }

    /// [`Self::at`] a wall time (`due_wall_ms`, Unix ms: a timeline entry, a minute
    /// boundary), as the time left until it from now.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))] // the Widgets Board timer
    pub fn at_wall(&self, key: JobKey, due_wall_ms: u64, job: Job<R>) {
        let left = due_wall_ms.saturating_sub(self.inner.clock.now_ms());
        self.after(key, Duration::from_millis(left), job);
    }

    pub fn cancel(&self, key: &JobKey) {
        let old = self.state().jobs.remove(key);
        drop(old);
    }

    /// Pending jobs and when they fall due, earliest first.
    pub fn pending(&self) -> Vec<(JobKey, u64)> {
        let st = self.state();
        let mut out: Vec<(JobKey, u64, u64)> = st
            .jobs
            .iter()
            .map(|(k, (due, seq, _))| (k.clone(), *due, *seq))
            .collect();
        out.sort_by_key(|(_, due, seq)| (*due, *seq));
        out.into_iter().map(|(k, due, _)| (k, due)).collect()
    }

    /// Run every job that is due now, earliest first (a job a job schedules runs too when
    /// it is due). No lock is held while a job runs. Returns how many ran.
    pub fn run_due(&self, app: &AppHandle<R>) -> usize {
        let mut ran = 0;
        loop {
            let job = {
                let mut st = self.state();
                if st.stopped {
                    return ran;
                }
                let now = self.inner.clock.mono_ms();
                let next = st
                    .jobs
                    .iter()
                    .filter(|(_, (due, _, _))| *due <= now)
                    .min_by_key(|(_, (due, seq, _))| (*due, *seq))
                    .map(|(k, _)| k.clone());
                match next.and_then(|k| st.jobs.remove(&k)) {
                    Some((_, _, job)) => job,
                    None => return ran,
                }
            };
            job(app);
            ran += 1;
        }
    }

    /// The app exits: pending jobs are dropped, the thread ends, nothing runs again.
    pub fn stop(&self) {
        let jobs = {
            let mut st = self.state();
            st.stopped = true;
            std::mem::take(&mut st.jobs)
        };
        drop(jobs);
        self.inner.changed.notify_all();
    }
}
