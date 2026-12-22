//! Thresholds, class names and fix directions shared by the diagnosis rules.
//!
//! Every threshold is documented in docs/reference/profiler-rules.md; the evaluation check
//! enforces it.

use crate::json::{Dict, Value};
use crate::py::round_value;

pub const COMMIT_MIN_COUNT: f64 = 20.0;
pub const COMMIT_MEAN_NS: f64 = 500_000.0;
pub const COMMIT_MIN_CORE_PERCENT: f64 = 2.0;
pub const FULL_DAMAGE_SHARE: f64 = 0.9;
pub const FULL_DAMAGE_MIN_PX: f64 = 1_000_000.0;
pub const UPLOAD_FULL_SHARE: f64 = 0.5;
pub const OVERDRAW_RATIO: f64 = 4.0;
pub const NO_CHANGE_FRAME_SHARE: f64 = 0.25;
pub const NO_CHANGE_MIN_FRAMES: f64 = 30.0;
pub const CALLBACK_OVER_REFRESH: f64 = 1.25;
pub const STORM_OVER_REFRESH: f64 = 1.5;
pub const STORM_TOTAL_PER_S: f64 = 400.0;
pub const COMPOSE_MIN_CORE_PERCENT: f64 = 8.0;
pub const IDLE_HANDLERS_PER_S: f64 = 4.0;
pub const IDLE_PROCESS_WAKEUPS_PER_S: f64 = 20.0;
pub const DUPLICATE_MIN_MIB: f64 = 4.0;
pub const PROCESS_CPU_CORE_PERCENT: f64 = 10.0;
pub const GROWTH_MIN_MIB: f64 = 32.0;
pub const GROWTH_MIN_PERCENT: f64 = 20.0;
pub const GROWTH_MIN_SECONDS: f64 = 10.0;
pub const COLLECTOR_CPU_PERCENT: f64 = 1.0;
pub const EVENTS_PER_S: f64 = 50_000.0;

/// `(rule, class, fix)`.
pub(crate) const RULES: &[(&str, &str, &str)] = &[
    (
        "main-thread-copy",
        "per-commit CPU copy on the main thread",
        "Copy only damaged rows, move the copy to a worker, or sample the SHM pool in place.",
    ),
    (
        "full-damage",
        "full-surface damage on every commit",
        "Client reports full-buffer damage; fix its damage or skip damage over an unchanged \
         buffer.",
    ),
    (
        "full-upload",
        "full-surface GPU upload instead of damage upload",
        "Upload only damaged rectangles; the compositor uploads whole surfaces.",
    ),
    (
        "overdraw",
        "overdraw: painted area far above damaged area",
        "Clip painting to per-output damage and skip layers covered by opaque windows.",
    ),
    (
        "no-change-frames",
        "repeated frame commit metadata",
        "Check presentation evidence, animations, cursor and damage before treating redraws as redundant.",
    ),
    (
        "idle-wakeups",
        "idle wakeups",
        "Park the named source until it has pending work; disarm finished timers.",
    ),
    (
        "frame-callback-rate",
        "frame callbacks above refresh rate",
        "Send frame callbacks once per presented frame, not once per commit.",
    ),
    (
        "commit-storm",
        "client commit storm",
        "Pace client commits by frame callbacks; coalesce replaceable commits in the compositor.",
    ),
    (
        "duplicate-copy",
        "surface CPU storage and Vulkan texture peaks",
        "Check simultaneous retention, scaling, CPU readers and fallback needs. A parked source may be needed to regenerate output.",
    ),
    (
        "memory-growth",
        "memory growth",
        "Find the growing owner (see Memory) and bound or evict it.",
    ),
    (
        "process-cpu",
        "process CPU hot spot",
        "Profile the named process (record --perf); the split lists every busy process.",
    ),
    (
        "profiler-overhead",
        "profiler overhead or evidence loss",
        "Compare collector overhead separately. Consider a larger ring only for overwrites.",
    ),
    (
        "compose-cost",
        "compose elapsed time",
        "Check sampled CPU and blocking in the dominant stage before optimizing.",
    ),
    (
        "deadline",
        "deadline misses",
        "Fix the stage named in the cause.",
    ),
];

/// One finding before `make`: everything but the class and fix text.
pub struct Finding {
    pub rule: &'static str,
    pub tier: i64,
    pub cost_ms: Value,
    pub symptom: String,
    pub numbers: Value,
    pub culprit: Value,
    pub entries: Vec<String>,
    pub episode: Value,
}

impl Finding {
    /// A finding without culprit, entries or episode; set those fields after.
    pub fn new(
        rule: &'static str,
        tier: i64,
        cost_ms: impl Into<Value>,
        symptom: String,
        numbers: Value,
    ) -> Self {
        Self {
            rule,
            tier,
            cost_ms: cost_ms.into(),
            symptom,
            numbers,
            culprit: Value::Null,
            entries: Vec::new(),
            episode: Value::Null,
        }
    }

    pub fn culprit(mut self, culprit: Value) -> Self {
        self.culprit = culprit;
        self
    }

    pub fn entries(mut self, entries: Vec<String>) -> Self {
        self.entries = entries;
        self
    }

    pub fn episode(mut self, episode: Option<&Value>) -> Self {
        self.episode = episode.cloned().unwrap_or_default();
        self
    }

    /// The finding as report data.
    pub fn make(self) -> Dict {
        let (_, class, fix) = RULES
            .iter()
            .find(|row| row.0 == self.rule)
            .copied()
            .unwrap_or(("", "", ""));
        let mut dict = Dict::new();
        dict.insert("rule", self.rule);
        dict.insert("class", class);
        dict.insert("tier", self.tier);
        dict.insert("cost_ms", round_value(&self.cost_ms, 2));
        dict.insert("symptom", self.symptom);
        dict.insert("numbers", self.numbers);
        dict.insert(
            "culprit",
            if self.culprit.truthy() {
                self.culprit
            } else {
                Value::Dict(Dict::new())
            },
        );
        dict.insert("entries", self.entries);
        dict.insert("fix", fix);
        dict.insert("episode", self.episode);

        dict
    }
}

/// Where the finding applies: the episode, or the whole capture.
pub fn place(episode: Option<&Value>) -> &str {
    episode.map_or("whole capture", |episode| episode["label"].s())
}
