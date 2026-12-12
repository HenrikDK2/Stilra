//! Attribute WM observations by monotonic time. The virtual keyboard sends a wrapping
//! millisecond timestamp which the compositor preserves in key-dispatch arg0.

use crate::common::{Result, json::Json};
use std::collections::BTreeMap;
use std::ops::Range;

#[derive(Default)]
pub(super) struct Switches {
    pub dispatched: usize,
    pub latency_ms: Vec<f64>,
    pub returns: usize,
    pub late: usize,
}

fn focus(events: &[Json], key: &Json) -> Option<(u64, u64, f64)> {
    let start = key.get("ts").as_f64()?;
    let end = start + key.get("dur").as_f64()?;
    events.iter().find_map(|e| {
        let ts = e.get("ts").as_f64()?;
        if !(start..=end).contains(&ts)
            || e.get("name").as_str()? != "focus-change"
            || e.get("ph").as_str()? != "i"
        {
            return None;
        }
        let args = e.get("args");
        let from = args.get("arg0").as_f64()? as u64;
        let to = args.get("arg1").as_f64()? as u64;
        (args.get("arg2").as_f64()? == 0.0 && from != 0 && to != 0 && from != to)
            .then_some((from, to, ts))
    })
}

/// A no-op dispatch, focus cleared on an empty workspace, or an unrelated map is not a switch.
/// Count reversals only within the original pair and across consecutive successful taps.
pub(super) fn switches(events: &[Json], sent: &[u64]) -> Switches {
    let mut result = Switches::default();
    let mut pair = None;
    let mut previous = None;

    for (index, &stamp) in sent.iter().enumerate() {
        let ms = (stamp / 1_000_000) as u32;
        let start = stamp as f64 / 1000.0;
        let dispatch = events.iter().find(|e| {
            let args = e.get("args");
            e.get("name").as_str() == Some("key-dispatch")
                && e.get("ph").as_str() == Some("X")
                && args.get("arg2").as_f64() == Some(1.0)
                && args.get("arg0").as_f64() == Some(f64::from(ms))
                && e.get("ts").as_f64().is_some_and(|ts| ts >= start)
        });
        result.dispatched += usize::from(dispatch.is_some());
        let Some((from, to, ts)) = dispatch.and_then(|key| focus(events, key)) else {
            previous = None;
            continue;
        };
        result.latency_ms.push((ts - start) / 1000.0);
        if sent
            .get(index + 1)
            .is_some_and(|next| ts >= *next as f64 / 1000.0)
        {
            result.late += 1;
        }
        let ids = (from.min(to), from.max(to));
        if *pair.get_or_insert(ids) == ids && previous == Some((to, from)) {
            result.returns += 1;
        }
        previous = Some((from, to));
    }
    result
}

struct Frame {
    at: i64,
    compose_ms: Option<f64>,
    miss: Option<String>,
    presented: bool,
}

pub(super) struct Frames(Vec<Frame>);

/// Reject a partial parse instead of silently turning an absent log into zero misses.
pub(super) fn frames(text: &str) -> Result<Frames> {
    let mut frames = Vec::new();
    for line in text.lines() {
        let row = Json::parse(line)?;
        let at = row.get("frame_ns").as_f64().ok_or("missing frame_ns")? as i64;
        let miss = match row.fields().iter().find(|(name, _)| name == "miss_reason") {
            Some((_, Json::Str(reason))) => Some(reason.clone()),
            Some((_, Json::Null)) if row.get("missed_vblank").as_bool() == Some(true) => {
                Some("vblank".into())
            }
            Some((_, Json::Null)) => None,
            _ => return Err("missing or invalid miss_reason".into()),
        };
        frames.push(Frame {
            at,
            miss,
            compose_ms: row
                .get("stages_ns")
                .get("compose")
                .as_f64()
                .map(|ns| ns / 1e6),
            presented: row.get("presented_ns").as_f64().is_some_and(|ns| ns > 0.0),
        });
    }
    if frames.is_empty() {
        return Err("no recorded frames".into());
    }
    Ok(Frames(frames))
}

#[derive(Default)]
pub(super) struct Summary<'a> {
    pub count: usize,
    pub compose_ms: Vec<f64>,
    pub misses: BTreeMap<&'a str, usize>,
    pub presented: usize,
}

impl Frames {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn summary(&self, window: Range<i64>) -> Summary<'_> {
        let mut summary = Summary::default();
        for frame in self.0.iter().filter(|frame| window.contains(&frame.at)) {
            summary.count += 1;
            summary.presented += usize::from(frame.presented);
            if let Some(reason) = frame.miss.as_deref() {
                *summary.misses.entry(reason).or_default() += 1;
            }
            summary.compose_ms.extend(frame.compose_ms);
        }
        summary
    }
}
