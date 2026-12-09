//! Realtime scheduling of the main loop: request it, survive RLIMIT_RTTIME and ask again.
use stilra_dbus::LatencyPriority;
use stilra_sys::{oom, scheduling};

/// Quiet period after a SIGXCPU demotion before realtime is requested again.
const COOLDOWN_NS: u64 = 10_000_000_000;

/// Main-loop stages recorded with [`scheduling::mark_phase`]; the event token sits above them.
pub(crate) const HANDLER: u64 = 1;
pub(crate) const DRAW: u64 = 3;
const STAGE_BITS: u32 = 8;

/// Record the stage (and event token) the main loop is in, for a demotion report.
pub(crate) fn phase(stage: u64, token: u64) {
    scheduling::mark_phase(stage | token << STAGE_BITS);
}

fn describe(phase: u64) -> String {
    let stage = match phase & ((1 << STAGE_BITS) - 1) {
        HANDLER => "event-handler",
        DRAW => "commit-and-draw",
        _ => "idle",
    };

    format!("{stage} token={:#x}", phase >> STAGE_BITS)
}

fn limit(value: u64) -> String {
    if value == u64::MAX {
        "unlimited".into()
    } else {
        format!("{value}us")
    }
}

fn log_limits() -> String {
    scheduling::realtime_limits().map_or_else(
        || "unknown".into(),
        |(soft, hard)| format!("soft={} hard={}", limit(soft), limit(hard)),
    )
}

/// Tracks a realtime grant that the kernel's RLIMIT_RTTIME warning took away.
#[derive(Default)]
pub(crate) struct Latency {
    demoted_at: Option<u64>,
}

impl Latency {
    /// Request low-latency scheduling, adjust the OOM score and log both.
    pub(crate) fn start() -> Self {
        let priority = LatencyPriority::request();
        stilra_log::info!(
            "startup",
            priority = priority,
            "Latency thread scheduling, RLIMIT_RTTIME {}",
            log_limits()
        );
        crate::backend::kms::frame_trace::latency_grant(priority);

        // Lowering needs CAP_SYS_RESOURCE; clients are raised in `restore_in_child` regardless.
        match oom::set_own(oom::COMPOSITOR_ADJUST) {
            Ok(()) => {}
            Err(error) => stilra_log::info!(
                "startup",
                "oom_score_adj stays {:?} ({error}); clients are raised to {}",
                oom::own(),
                oom::CLIENT_ADJUST
            ),
        }

        Self::default()
    }

    /// Report a SIGXCPU demotion; request realtime again after the cooldown.
    pub(crate) fn tick(&mut self) {
        phase(0, 0);
        let now = stilra_sys::time::monotonic_ns();

        if let Some(demotion) = scheduling::take_demotion() {
            self.demoted_at = Some(now);
            // Profiles report the grant per frame; a demoted thread no longer holds it.
            crate::backend::kms::frame_trace::latency_grant(LatencyPriority::Unchanged);
            stilra_log::warn!(
                "scheduling",
                "Realtime thread ran past the RLIMIT_RTTIME soft limit ({}) {} time(s) and was \
                 demoted to SCHED_OTHER during {}",
                log_limits(),
                demotion.count,
                describe(demotion.phase)
            );
        } else if self
            .demoted_at
            .is_some_and(|at| now.saturating_sub(at) >= COOLDOWN_NS)
        {
            let priority = LatencyPriority::request();
            let regained = matches!(priority, LatencyPriority::RealtimeKitRoundRobin);
            stilra_log::info!(
                "scheduling",
                "Realtime requested again after cooldown: {priority:?}"
            );
            crate::backend::kms::frame_trace::latency_grant(priority);
            self.demoted_at = (!regained).then_some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_names_stage_and_token() {
        phase(DRAW, 0x12);
        assert_eq!(
            describe(DRAW | 0x12 << STAGE_BITS),
            "commit-and-draw token=0x12"
        );
        assert_eq!(describe(0), "idle token=0x0");
    }

    #[test]
    fn unlimited_limit_is_named() {
        assert_eq!(limit(u64::MAX), "unlimited");
        assert_eq!(limit(5), "5us");
    }
}
