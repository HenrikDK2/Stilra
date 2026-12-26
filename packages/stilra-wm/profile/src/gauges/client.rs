//! Impact on clients: commit rate per client under the compositor, direct-scanout hit rate and
//! extra copies per composed frame. A frame's surface rows carry optional `direct_scanout`
//! (bool) and `copies` (count) fields; without them the gauge says unobserved, never zero.

use crate::json::Value;
use crate::obj;
use crate::py::round;
use std::collections::{BTreeMap, HashSet};

#[derive(Default)]
struct Client {
    commits: HashSet<i64>,
}

fn ratio(numerator: f64, denominator: f64, digits: usize) -> Value {
    if denominator > 0.0 {
        Value::Float(round(numerator / denominator, digits))
    } else {
        Value::Null
    }
}

pub(super) fn summarize(frames: &[Value]) -> Value {
    let composed: Vec<&Value> = frames
        .iter()
        .filter(|frame| {
            frame["frame_ns"].as_i64().is_some() && frame["duration_ns"].as_i64().is_some()
        })
        .collect();
    let unique: HashSet<_> = composed
        .iter()
        .filter_map(|frame| frame["frame_ns"].as_i64())
        .collect();
    let stamps = unique.iter().copied();
    let (first, last) = stamps.fold((i64::MAX, i64::MIN), |(low, high), ns| {
        (low.min(ns), high.max(ns))
    });

    if composed.len() < 2 || last <= first {
        return obj! { "available" => false, "reason" => "fewer than two composed frames" };
    }

    let seconds = last.abs_diff(first) as f64 / 1e9;
    let mut clients: BTreeMap<i64, Client> = BTreeMap::new();
    let (mut hits, mut observed_scanout) = (0.0, 0.0);
    let (mut copies, mut observed_copies) = (0.0, 0.0);

    for frame in frames {
        let direct = frame["direct_scanout"].as_bool();
        if let Some(value) = direct {
            observed_scanout += 1.;
            hits += f64::from(value);
        }

        if frame["frame_ns"].as_i64().is_none() || frame["duration_ns"].as_i64().is_none() {
            continue;
        }

        let (mut frame_copies, mut copy_seen) = (0.0, false);

        for surface in frame["surfaces"].items() {
            if let (Some(id), Some(sequence)) = (
                surface["surface_id"].as_i64(),
                surface["commit_sequence"].as_i64(),
            ) {
                clients.entry(id).or_default().commits.insert(sequence);
            }

            if direct.is_none()
                && let Some(direct) = surface["direct_scanout"].as_bool()
            {
                observed_scanout += 1.0;
                hits += f64::from(u8::from(direct));
            }

            if let Some(count) = surface["copies"].as_f64() {
                frame_copies += count;
                copy_seen = true;
            }
        }

        if copy_seen {
            copies += frame_copies;
            observed_copies += 1.0;
        }
    }

    let rates: Vec<Value> = clients
        .iter()
        .map(|(id, client)| {
            obj! { "surface_id" => *id, "commits_per_s" => round(client.commits.len().saturating_sub(1) as f64 / seconds, 3) }
        })
        .collect();

    obj! {
        "available" => true,
        "window_s" => round(seconds, 3),
        "composed_frames_per_s" => round((unique.len()-1) as f64 / seconds, 3),
        "clients" => rates,
        "direct_scanout_hit_rate" => ratio(hits, observed_scanout, 4),
        "direct_scanout_observed" => observed_scanout,
        "extra_copies_per_frame" => ratio(copies, observed_copies, 4),
        "copy_frames_observed" => observed_copies,
    }
}
