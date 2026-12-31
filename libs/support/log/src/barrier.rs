use super::{LOGGER, VERSION, commit, emit, initialized, record_drop, repeat, sink};
use std::{
    backtrace::Backtrace,
    fmt,
    io::{self, Write as _},
    sync::mpsc,
};

fn barrier(message: impl FnOnce(mpsc::Sender<()>) -> sink::Message) -> bool {
    let Some(logger) = LOGGER.get() else {
        return true;
    };

    let Some(sender) = &logger.sender else {
        return true;
    };

    let (done, wait) = mpsc::channel();
    let mut request = message(done);

    // Bound queue admission even with a paused session clock. A hung writer
    // cannot acknowledge a flush, and a panic hook must never wait forever.
    for _ in 0..100 {
        match sender.try_send(request) {
            Ok(())
                if wait
                    .recv_timeout(std::time::Duration::from_millis(900))
                    .is_ok() =>
            {
                return true;
            }
            Err(mpsc::TrySendError::Full(pending)) => {
                request = pending;
                std::thread::park_timeout(std::time::Duration::from_millis(1));
            }
            _ => break,
        }
    }

    record_drop(logger);
    false
}

/// Drain queued diagnostics before explicit exit or exec.
pub fn flush() {
    if let Some(logger) = LOGGER.get()
        && logger.sender.is_none()
        && let Some(summary) = logger.repeat_gate.take_suppressed()
    {
        let line = repeat::format_suppressed_line(
            logger.component,
            summary,
            stilra_sys_runtime::time::monotonic_ns(),
        );
        let _ok = io::stderr().write_all(line.as_bytes()).is_ok();
    }

    barrier(sink::Message::Flush);
}

/// Save a fatal diagnostic at its call site and flush before returning.
#[track_caller]
pub fn fatal(message: impl fmt::Display) {
    if !initialized() {
        eprintln!("{message}");
        let tail = crate::flight::format_tail();
        if !tail.is_empty() {
            eprintln!("Flight recorder:\n{tail}");
        }

        return;
    }

    crate::error!("fatal", "{message}");
    let at = std::panic::Location::caller();
    crash(format_args!("{message} at {at}"), Some(at));
}

/// `at` heads the report as `crash_at=file:line`, the one field reports may export.
pub(super) fn crash(message: fmt::Arguments<'_>, at: Option<&std::panic::Location<'_>>) -> bool {
    barrier(|done| {
        let at = at.map_or_else(String::new, |at| {
            format!("crash_at={}:{}\n", at.file(), at.line())
        });
        let flight_tail = crate::flight::format_tail();
        let flight_section = if flight_tail.is_empty() {
            String::new()
        } else {
            format!("\nFlight recorder:\n{flight_tail}")
        };
        let detail = format!(
            "{at}{message}\nversion={VERSION} commit={}\n{}{flight_section}",
            commit(),
            Backtrace::force_capture()
        );
        sink::Message::Crash(detail, emit::wall().as_nanos(), done)
    })
}
