//! The per-frame stage list and the sample names that feed it.

pub const STAGES: [&str; 18] = [
    "compose",
    "damage",
    "blur",
    "shadow",
    "scale",
    "icc",
    "upload",
    "record",
    "submit",
    "fence",
    "flip",
    "flip_event",
    "feedback",
    "frame_callbacks",
    "capture",
    "commit_ready",
    "timer_late",
    "gpu",
];

/// Stages the report derives from samples of another name: `(stage, sample name)`.
/// Stages in neither this list nor emitted under their own name never fill.
pub const SOURCES: [(&str, &str); 6] = [
    ("flip", "page-flip"),
    ("flip_event", "page-flip"),
    ("feedback", "presentation-feedback"),
    ("frame_callbacks", "kms-frame-callbacks"),
    ("capture", "capture-readback"),
    ("timer_late", "kms-repaint-deadline"),
];

/// Stage a span sample feeds, if any.
pub fn stage_of(sample: &str) -> Option<&'static str> {
    // perf-ok: small fixed lists
    STAGES
        .iter()
        .find(|stage| **stage == sample)
        .copied()
        .or_else(|| {
            SOURCES
                .iter()
                .find(|(_, source)| *source == sample)
                .map(|(stage, _)| *stage)
        })
}

/// Names the profiler thread must never evict: every stage and its source samples.
pub fn is_stage_sample(name: &str) -> bool {
    stage_of(name).is_some()
        || SOURCES.iter().any(|(_, source)| *source == name)
        || (name.starts_with("gpu-")
            && !name.starts_with("gpu-job-")
            && !name.starts_with("gpu-pipeline-"))
}

#[derive(Clone, Copy, Default)]
pub struct Stages(pub [Option<u64>; STAGES.len()]);

impl Stages {
    pub fn add(&mut self, name: &str, duration: u64) {
        // perf-ok: small fixed list
        if let Some(index) = STAGES.iter().position(|stage| *stage == name) {
            let stage = &mut self.0[index];
            *stage = Some(stage.unwrap_or(0).saturating_add(duration));
        }
    }

    pub fn get(&self, name: &str) -> Option<u64> {
        STAGES
            .iter()
            .position(|stage| *stage == name)
            .and_then(|index| self.0[index])
    }

    pub fn miss_reason(&self, refresh_ns: u64) -> &'static str {
        for (stage, reason) in [
            ("compose", "\"compose_over_budget\""),
            ("timer_late", "\"repaint_timer_late\""),
            ("fence", "\"fence\""),
            ("flip", "\"scanout\""),
        ] {
            if self
                .get(stage)
                .is_some_and(|duration| duration > refresh_ns)
            {
                return reason;
            }
        }

        "null"
    }
}

#[cfg(test)]
#[path = "../../../profile/src/evaluate/emitter.rs"]
mod emitter;
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    /// Every stage must have an emitter: a span under its own name in the wm sources, or a
    /// derived source sample. A renamed span otherwise leaves the stage null in every capture.
    #[test]
    fn every_stage_has_an_emitter() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .canonicalize()
            .unwrap();
        let mut text = std::collections::BTreeSet::new();
        collect(&root, &mut text);

        // `timer_late` is stamped from the `kms-repaint-deadline` number event, not a span.
        let derived = ["flip", "flip_event", "gpu", "commit_ready", "timer_late"];
        let missing: Vec<_> = STAGES
            .iter()
            .filter(|stage| !derived.contains(stage))
            .filter(|stage| {
                let sample = SOURCES
                    .iter()
                    .find(|(s, _)| s == *stage)
                    .map_or(**stage, |(_, source)| *source);
                !text.contains(sample)
            })
            .collect();
        assert!(missing.is_empty(), "stages without an emitter: {missing:?}");
    }

    fn collect(dir: &std::path::Path, out: &mut std::collections::BTreeSet<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                if !["target", "tests", "profile-report", "profile"]
                    .iter()
                    .any(|d| path.ends_with(d))
                    || path.ends_with("src/profile")
                {
                    collect(&path, out);
                }
            } else if kind.is_file()
                && path.extension().is_some_and(|e| e == "rs")
                && !path
                    .file_stem()
                    .unwrap()
                    .to_string_lossy()
                    .ends_with("tests")
            {
                emitter::collect(&std::fs::read_to_string(path).unwrap(), true, out);
            }
        }
    }

    #[test]
    fn stage_samples_are_never_evicted() {
        for stage in STAGES {
            assert!(crate::retention::priority(stage), "{stage}");
        }
        assert!(crate::retention::priority("capture-readback"));
    }
}
