//! Bucket features and labels (`bucket_features`, `cadence`, `classify`).

use crate::diag_stats::{Context, Ordered, arg, argi, stamp};
use crate::json::Value;
use crate::obj;

// Thresholds documented in docs/reference/profiler-rules.md#episode-detection.
pub(crate) const TYPING_KEYS_PER_S: f64 = 3.0;
pub(crate) const POINTER_MOTION_PER_S: f64 = 8.0;
pub(crate) const CADENCE_MIN_HZ: f64 = 24.0;
pub(crate) const CADENCE_MAX_CV: f64 = 0.35;
pub(crate) const IDLE_COMMITS_PER_S: f64 = 1.0;
pub(crate) const IDLE_FRAMES_PER_S: f64 = 2.0;

pub struct Features<'a> {
    focus: Vec<i128>,
    frames: f64,
    keys: f64,
    motion: f64,
    button: bool,
    held: bool,
    kb_targets: Vec<i128>,
    ptr_targets: Vec<i128>,
    grab: Option<&'a Value>,
    commits: Ordered<i128, Vec<i64>>,
    commit_rate: f64,
}

/// Last keyboard and pointer delivery targets across buckets.
#[derive(Default)]
pub struct Previous {
    kb: Option<i128>,
    ptr: Option<i128>,
    held: bool,
}

pub fn features<'a>(context: &Context<'a>, begin: i64, end: i64) -> Features<'a> {
    let seconds = (end - begin) as f64 / 1e9;
    let rate = |name: &str| context.window_instants(name, begin, end).len() as f64 / seconds;
    let buttons = context.window_instants("pointer-button-dispatch", begin, end);
    let mut button = buttons.last().copied();
    let mut keys = 0;
    let mut motions = 0;
    let kb_targets = context
        .window_instants("key-delivery-surface", begin, end)
        .iter()
        .map(|event| argi(event, 0))
        .collect();
    let ptr_targets = context
        .window_instants("pointer-delivery-surface", begin, end)
        .iter()
        .filter(|event| !arg(event, 1).truthy())
        .map(|event| argi(event, 0))
        .collect();
    let mut grab = None;
    let mut commits: Ordered<i128, Vec<i64>> = Ordered::default();

    for index in context.window_spans(begin, end) {
        let span = context.spans[index];

        match span["name"].s() {
            "key-dispatch" => keys += 1,
            "pointer-dispatch" => motions += 1,
            "pointer-button-dispatch" if button.is_none_or(|last| stamp(span) >= stamp(last)) => {
                button = Some(span)
            }
            "window-grab" if grab.is_none() => grab = Some(span),
            "client-commit" => commits.entry(argi(span, 0), Vec::new).push(stamp(span)),
            _ => {}
        }
    }

    let total: usize = commits.values().map(Vec::len).sum();

    Features {
        focus: context
            .window_instants("focus-change", begin, end)
            .iter()
            .map(|event| argi(event, 2))
            .collect(),
        frames: rate("output-frame"),
        // Current dispatches are spans. Older recordings and fixtures use instants.
        keys: rate("key-dispatch") + f64::from(keys) / seconds,
        motion: rate("pointer-dispatch") + f64::from(motions) / seconds,
        button: button.is_some(),
        held: button.is_some_and(|event| arg(event, 2).truthy()),
        kb_targets,
        ptr_targets,
        grab,
        commits,
        commit_rate: total as f64 / seconds,
    }
}

/// Return (hz, coefficient of variation) of commit intervals.
fn cadence(times: &[i64]) -> Option<(f64, f64)> {
    let gaps: Vec<i128> = times
        .windows(2)
        .filter(|pair| pair[1] > pair[0])
        .map(|pair| i128::from(pair[1] - pair[0]))
        .collect();

    if gaps.len() < 4 {
        return None;
    }

    let count = gaps.len() as i128;
    let sum: i128 = gaps.iter().sum();
    let squares: i128 = gaps.iter().map(|gap| gap * gap).sum();
    let average = sum as f64 / count as f64;
    let variance = (count * squares - sum * sum) as f64 / (count * count) as f64;

    Some((1e9 / average, variance.sqrt() / average))
}

fn switches(previous: Option<i128>, targets: &[i128]) -> usize {
    let mut last = previous;
    let mut count = 0;

    for &target in targets {
        count += usize::from(last != Some(target));
        last = Some(target);
    }

    count
}

/// Return label, detail for one bucket of features.
pub fn classify(features: &Features, previous: &mut Previous) -> (String, Value) {
    let (kb, ptr) = (&features.kb_targets, &features.ptr_targets);
    let switches_kb = switches(previous.kb, kb);
    let switches_ptr = switches(previous.ptr, ptr);
    previous.kb = kb.last().copied().or(previous.kb);
    previous.ptr = ptr.last().copied().or(previous.ptr);
    if features.button {
        previous.held = features.held;
    }

    let label = |text: &str| (text.to_owned(), Value::Null);

    if let Some(grab) = features.grab {
        return label(if arg(grab, 1).truthy() {
            "window resize"
        } else {
            "window move"
        });
    }

    if !features.focus.is_empty() {
        return label(if features.focus.contains(&1) {
            "focus switching (pointer)"
        } else {
            "focus switching (keyboard)"
        });
    }

    if switches_kb >= 1 && features.keys >= 1.0 {
        return label("focus switching (keyboard)");
    }

    if switches_ptr >= 2 {
        return label("focus switching (pointer)");
    }

    if features.motion >= POINTER_MOTION_PER_S {
        return label(if previous.held {
            "window move/resize (inferred: pointer drag)"
        } else {
            "pointer motion"
        });
    }

    if features.keys >= TYPING_KEYS_PER_S {
        return label("typing");
    }

    for (surface, times) in features.commits.iter() {
        if let Some((hz, cv)) = cadence(times)
            && hz >= CADENCE_MIN_HZ
            && cv <= CADENCE_MAX_CV
        {
            return (
                "video/game cadence".to_owned(),
                obj! { "surface" => *surface, "hz" => hz },
            );
        }
    }

    if features.button || features.motion > 0. {
        return label("pointer activity");
    }

    if features.commit_rate < IDLE_COMMITS_PER_S && features.keys == 0.0 {
        return label(if features.frames >= IDLE_FRAMES_PER_S {
            "compositor-only redraw"
        } else {
            "idle"
        });
    }

    label("client activity")
}
