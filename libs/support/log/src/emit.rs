//! Record formatting, queue dispatch, and rate-limited flight-recorder error dumps.

use std::{
    fmt::{self, Write},
    io::{self, Write as _},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{LOGGER, Level, Logger, flight, record_drop, repeat, sink};

const MAX_LINE: usize = 8192;
const ERROR_FLIGHT_COOLDOWN_NS: u64 = 5_000_000_000;
const ERROR_FLIGHT_ENTRIES: usize = 16;

static LAST_ERROR_FLIGHT_NS: AtomicU64 = AtomicU64::new(u64::MAX);

struct Line(String);

impl fmt::Write for Line {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        for chunk in value.split_inclusive(['\n', '\r']) {
            let remaining = MAX_LINE - self.0.len();
            let end = chunk.floor_char_boundary(remaining.min(chunk.len()));
            let text = &chunk[..end];

            if let Some(body) = text.strip_suffix(['\n', '\r']) {
                self.0.push_str(body);

                if end < remaining {
                    self.0
                        .push_str(if text.ends_with('\n') { "\\n" } else { "\\r" });
                }
            } else {
                self.0.push_str(text);
            }

            if end < chunk.len() || self.0.len() == MAX_LINE {
                return Err(fmt::Error);
            }
        }

        Ok(())
    }
}

pub(crate) fn wall() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

fn format_line(
    component: &'static str,
    mono_ns: u64,
    level: Level,
    category: &str,
    fields: fmt::Arguments<'_>,
    message: fmt::Arguments<'_>,
) -> String {
    let timestamp = wall();
    let mut line = Line(String::with_capacity(256));
    let _ok = write!(
        line,
        "wall={}.{:09} mono_ns={} pid={} level={level:?} component={} \
         category={category}{fields} msg={message}",
        timestamp.as_secs(),
        timestamp.subsec_nanos(),
        mono_ns,
        std::process::id(),
        component
    )
    .is_ok();
    line.0.push('\n');
    line.0
}

fn send_line(logger: &Logger, line: String, urgent: bool) {
    let Some(sender) = &logger.sender else {
        let _ok = io::stderr().write_all(line.as_bytes()).is_ok();
        return;
    };

    if sender.try_send(sink::Message::Line(line, urgent)).is_err() {
        record_drop(logger);
    }
}

fn should_dump_flight_on_error(now_ns: u64) -> bool {
    if !flight::has_entries() {
        return false;
    }

    let last = LAST_ERROR_FLIGHT_NS.load(Ordering::Relaxed);
    let ready = last == u64::MAX || now_ns.saturating_sub(last) >= ERROR_FLIGHT_COOLDOWN_NS;
    if !ready {
        return false;
    }

    LAST_ERROR_FLIGHT_NS
        .compare_exchange(last, now_ns, Ordering::AcqRel, Ordering::Relaxed)
        .is_ok()
}

#[doc(hidden)]
pub fn record(
    level: Level,
    category: &str,
    fields: fmt::Arguments<'_>,
    message: fmt::Arguments<'_>,
) {
    let Some(logger) = LOGGER.get() else {
        return;
    };

    let mono_ns = stilra_sys_runtime::time::monotonic_ns();
    let signature = repeat::hash_record(level, category, fields, message);
    let repeat::RepeatDecision::Emit(suppressed) = logger
        .repeat_gate
        .check(level, category, signature, mono_ns)
    else {
        return;
    };

    if let Some(summary) = suppressed {
        let summary_line = repeat::format_suppressed_line(logger.component, summary, mono_ns);
        send_line(logger, summary_line, summary.level >= Level::Warn);
    }

    let line = format_line(logger.component, mono_ns, level, category, fields, message);
    send_line(logger, line, level >= Level::Warn);

    if level == Level::Error && should_dump_flight_on_error(mono_ns) {
        let tail = flight::format_inline_tail(ERROR_FLIGHT_ENTRIES);
        if !tail.is_empty() {
            let flight_line = format_line(
                logger.component,
                mono_ns,
                Level::Error,
                "flight",
                format_args!(""),
                format_args!("{tail}"),
            );
            send_line(logger, flight_line, true);
        }
    }
}
