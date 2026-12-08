//! Capture of the plugin's `log` records: one process-wide `::log::Log` that copies every
//! record into the channels of its subscribers. A command logs before it returns, so the
//! records of a call are in the channel when `App::call` comes back (no waiting).

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, Once};

/// One log record as text.
#[derive(Debug, Clone)]
pub struct Line {
    pub level: ::log::Level,
    pub target: String,
    pub message: String,
}

static SUBSCRIBERS: Mutex<Vec<Sender<Line>>> = Mutex::new(Vec::new());

struct Capture;

impl ::log::Log for Capture {
    fn enabled(&self, _: &::log::Metadata) -> bool {
        true
    }

    fn log(&self, r: &::log::Record) {
        let line = Line {
            level: r.level(),
            target: r.target().to_string(),
            message: r.args().to_string(),
        };
        // A dropped receiver unsubscribes.
        SUBSCRIBERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|tx| tx.send(line.clone()).is_ok());
    }

    fn flush(&self) {}
}

/// Records logged from now on (by any thread of the process). Tests run in parallel:
/// filter by something of your own (an id) in the message.
pub fn subscribe() -> Receiver<Line> {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        ::log::set_logger(&Capture).expect("no other logger in the test binary");
        ::log::set_max_level(::log::LevelFilter::Debug);
    });
    let (tx, rx) = channel();
    SUBSCRIBERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(tx);
    rx
}

/// Slots named by the activity-limit warnings of activity `id` among `lines`, in order
/// (`activity "<id>" activity.limits: <slot> — <note>`; the note text is not compared).
pub fn activity_limit_slots(lines: impl IntoIterator<Item = Line>, id: &str) -> Vec<String> {
    let prefix = format!("activity \"{id}\" activity.limits: ");
    lines
        .into_iter()
        .filter(|l| l.level == ::log::Level::Warn)
        .filter_map(|l| {
            let rest = l.message.strip_prefix(&prefix)?;
            Some(rest.split(" — ").next()?.to_string())
        })
        .collect()
}
