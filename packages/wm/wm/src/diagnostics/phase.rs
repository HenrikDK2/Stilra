//! Startup phase marks: microseconds since the first mark, one log record each.

use std::{sync::OnceLock, time::Instant};

static START: OnceLock<Instant> = OnceLock::new();

/// Logs that startup reached `name`; `scripts/bench/bench-startup` reads these records.
pub(crate) fn phase(name: &'static str) {
    let micros = START.get_or_init(Instant::now).elapsed().as_micros();

    stilra_log::info!(
        "startup",
        phase = name,
        since_start_us = micros,
        "startup phase"
    );
}
