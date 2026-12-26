//! Spans from a request to the first presented frame of what it asked for.
use std::collections::{BTreeMap, HashMap};

use stilra_trace::profile::Sample;

/// `ux-request` kinds: the first argument of the instant the wm records when a request arrives.
/// A kind in `NEW_SURFACE` ends at the first presented frame of a surface created after the
/// request; any other ends at the first presented frame after it. Files, portal and
/// notification are derived from app ids (no request), greeter and login are recorded by the
/// session that owns them.
pub const LAUNCHER: u64 = 1;
pub const WORKSPACE_SWITCH: u64 = 5;
pub const RESUME: u64 = 8;
pub const VT_SWITCH: u64 = 9;
pub const OUTPUT_HOTPLUG: u64 = 10;
pub const MODE_CHANGE: u64 = 11;

pub const KINDS: [(u64, &str); 11] = [
    (LAUNCHER, "launcher-open"),
    (2, "file-manager-open"),
    (3, "portal-dialog"),
    (4, "notification"),
    (WORKSPACE_SWITCH, "workspace-switch"),
    (6, "greeter-ready"),
    (7, "login-first-frame"),
    (RESUME, "resume"),
    (VT_SWITCH, "vt-switch"),
    (OUTPUT_HOTPLUG, "output-hotplug"),
    (MODE_CHANGE, "mode-change"),
];

pub const INTERACTIVE: &[&str] = &[
    "launcher-open",
    "file-manager-open",
    "portal-dialog",
    "notification",
    "workspace-switch",
];

pub const TRANSITIONS: &[&str] = &[
    "greeter-ready",
    "login-first-frame",
    "resume",
    "vt-switch",
    "output-hotplug",
    "mode-change",
];

const NEW_SURFACE: [u64; 3] = [1, 6, 7];

/// A span longer than this paired the request with an unrelated surface.
const LONGEST_NS: u64 = 30_000_000_000;

fn name(kind: u64) -> Option<&'static str> {
    KINDS
        .iter()
        .find(|(code, _)| *code == kind)
        .map(|(_, n)| *n)
}

/// Kinds whose request the wm cannot see: the span starts at the surface's first commit.
fn implicit_kind(app_id: &str) -> Option<u64> {
    match app_id {
        "files" => Some(2),
        "notifications" => Some(4),
        id if id.contains("portal") => Some(3),
        _ => None,
    }
}

pub(super) fn resolve(
    samples: &[Sample],
    presents: &[u64],
    app_ids: &BTreeMap<u64, String>,
) -> BTreeMap<&'static str, Vec<u64>> {
    let flips: HashMap<u64, u64> = samples
        .iter()
        .filter(|sample| sample.name == "page-flip")
        .map(|sample| (sample.args[0], sample.args[1]))
        .collect();
    let mut first_present = HashMap::<u64, u64>::new();
    let mut first_commit = HashMap::<u64, u64>::new();
    let mut requests = Vec::new();

    for sample in samples {
        match sample.name {
            "frame-surface" => {
                if let Some(&at) = flips.get(&sample.args[0]) {
                    let first = first_present.entry(sample.args[2]).or_insert(at);
                    *first = (*first).min(at);
                }
            }
            "client-commit" if sample.args[2] == 0 => {
                first_commit
                    .entry(sample.args[0])
                    .or_insert(sample.timestamp_ns);
            }
            "ux-request" => requests.push((sample.args[0], sample.timestamp_ns)),
            _ => {}
        }
    }

    let mut spans = BTreeMap::<&'static str, Vec<u64>>::new();
    let mut push = |kind: u64, start: u64, end: Option<u64>| {
        if let Some(span) = end
            .and_then(|end| end.checked_sub(start))
            .filter(|s| *s <= LONGEST_NS)
            && let Some(name) = name(kind)
        {
            spans.entry(name).or_default().push(span);
        }
    };

    let mut matched = std::collections::HashSet::new();
    for &(kind, start) in &requests {
        let end = if NEW_SURFACE.contains(&kind) {
            first_present
                .iter()
                .filter(|(surface, at)| {
                    !matched.contains(*surface)
                        && (kind != LAUNCHER
                            || app_ids.get(surface).is_some_and(|id| {
                                matches!(
                                    id.as_str(),
                                    "stilra-seek" | "seek" | "launcher" | "stilra-launcher"
                                )
                            }))
                        && first_commit
                            .get(surface)
                            .is_some_and(|c| *c >= start && *c <= **at)
                })
                .min_by_key(|(surface, at)| (**at, **surface))
                .map(|(&surface, &at)| {
                    matched.insert(surface);
                    at
                })
        } else {
            presents
                .get(presents.partition_point(|&flip| flip < start))
                .copied()
        };
        push(kind, start, end);
    }

    let explicit: std::collections::HashSet<u64> = requests.iter().map(|(kind, _)| *kind).collect();

    for (surface, id) in app_ids {
        let Some(kind) = implicit_kind(id).filter(|kind| !explicit.contains(kind)) else {
            continue;
        };
        push(
            kind,
            first_commit.get(surface).copied().unwrap_or(u64::MAX),
            first_present.get(surface).copied(),
        );
    }

    spans
}
