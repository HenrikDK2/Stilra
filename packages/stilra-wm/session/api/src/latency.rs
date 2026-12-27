//! Realtime scheduling of the main loop: request it, survive RLIMIT_RTTIME and ask again.
use stilra_dbus::LatencyPriority;
use stilra_sys::{oom, scheduling};

/// Quiet period after a SIGXCPU demotion before realtime is requested again.
const COOLDOWN_NS: u64 = 10_000_000_000;

/// Main-loop stage that handles one event, for [`phase`].
pub const HANDLER: u64 = 1;
/// Main-loop stage that commits and draws, for [`phase`].
pub const DRAW: u64 = 3;
/// The event token sits above the stage in a recorded phase.
const STAGE_BITS: u32 = 8;

/// Record the stage (and event token) the main loop is in, for a demotion report.
#[inline]
pub fn phase(stage: u64, token: u64) {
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
pub struct Latency {
    demoted_at: Option<u64>,
    /// Told every change of the thread's scheduling.
    granted: fn(LatencyPriority),
}

impl Latency {
    /// Request low-latency scheduling, adjust the OOM score and log both.
    pub fn start(granted: fn(LatencyPriority)) -> Self {
        let priority = LatencyPriority::request_with_realtime(
            std::env::var("STILRA_REALTIME").as_deref() == Ok("1"),
        );
        stilra_log::info!(
            "startup",
            priority = priority,
            "Latency thread scheduling, RLIMIT_RTTIME {}",
            log_limits()
        );
        granted(priority);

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

        Self {
            demoted_at: None,
            granted,
        }
    }

    /// Report a SIGXCPU demotion; request realtime again after the cooldown.
    pub fn tick(&mut self) {
        phase(0, 0);
        let now = stilra_sys::time::monotonic_ns();

        if let Some(demotion) = scheduling::take_demotion() {
            self.demoted_at = (demotion.failures == 0).then_some(now);
            // Only report a lost grant when the kernel confirms demotion.
            if scheduling::current_policy() == Some(0) {
                (self.granted)(LatencyPriority::Unchanged);
            }
            if demotion.failures > 0 {
                stilra_log::warn!(
                    "scheduling",
                    "SIGXCPU scheduler demotion failed {} time(s); automatic realtime retry disabled",
                    demotion.failures
                );
            }

            stilra_log::warn!(
                "scheduling",
                "Realtime thread ran past the RLIMIT_RTTIME soft limit ({}) {} time(s) (successful demotions: {}) during {}",
                log_limits(),
                demotion.count,
                demotion.count.saturating_sub(demotion.failures),
                describe(demotion.phase)
            );
        } else if self
            .demoted_at
            .is_some_and(|at| now.saturating_sub(at) >= COOLDOWN_NS)
        {
            let priority = LatencyPriority::request_with_realtime(true);
            let regained = matches!(priority, LatencyPriority::RealtimeKitRoundRobin);
            stilra_log::info!(
                "scheduling",
                "Realtime requested again after cooldown: {priority:?}"
            );
            (self.granted)(priority);
            self.demoted_at = (!regained).then_some(now);
        }
    }
}
