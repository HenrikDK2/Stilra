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

fn focus(events: &[Json], start: f64, end: f64, cause: f64) -> Option<(u64, u64, f64)> {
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
        (args.get("arg2").as_f64()? == cause && from != 0 && to != 0 && from != to)
            .then_some((from, to, ts))
    })
}

/// A no-op dispatch, focus cleared on an empty workspace, or an unrelated map is not a switch.
/// Count reversals only within the original pair and across consecutive successful taps.
pub(super) fn switches(events: &[Json], sent: &[u64]) -> Switches {
    observations(events, sent, None)
}

/// Each timed motion has its own synchronous roundtrip. Neither an unrelated focus
/// during the following pause nor a key/button focus inside the interval qualifies.
pub(super) fn cursor(events: &[Json], sent: &[u64], lags: &[f64]) -> Switches {
    observations(events, sent, Some(lags))
}

fn observations(events: &[Json], sent: &[u64], lags: Option<&[f64]>) -> Switches {
    let mut result = Switches::default();
    let mut pair = None;
    let mut previous = None;

    for (index, &stamp) in sent.iter().enumerate() {
        let ms = (stamp / 1_000_000) as u32;
        let start = stamp as f64 / 1000.0;
        // perf-ok: small bounded `events`; linear scan beats building an index
        let dispatch = events.iter().find(|e| {
            if let Some(lags) = lags {
                return e.get("name").as_str() == Some("pointer-motion")
                    && e.get("ph").as_str() == Some("i")
                    && e.get("ts")
                        .as_f64()
                        .zip(lags.get(index))
                        .is_some_and(|(ts, lag)| (start..=start + lag * 1000.0).contains(&ts));
            }
            let args = e.get("args");
            e.get("name").as_str() == Some("key-dispatch")
                && e.get("ph").as_str() == Some("X")
                && args.get("arg2").as_f64() == Some(1.0)
                && args.get("arg0").as_f64() == Some(f64::from(ms))
                && e.get("ts").as_f64().is_some_and(|ts| ts >= start)
        });
        result.dispatched += usize::from(dispatch.is_some());
        let change = dispatch.and_then(|event| {
            let at = event.get("ts").as_f64()?;
            if let Some(lags) = lags {
                focus(events, at, start + lags[index] * 1000.0, 2.0)
            } else {
                focus(events, at, at + event.get("dur").as_f64()?, 0.0)
            }
        });
        let Some((from, to, ts)) = change else {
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

pub(super) fn focus_restored(window: &Range<i64>, events: &[Json]) -> &'static str {
    let changes: Vec<_> = events
        .iter()
        .filter_map(|event| {
            let at = (event.get("ts").as_f64()? * 1000.0).round() as i64;
            if !window.contains(&at) || event.get("name").as_str()? != "focus-change" {
                return None;
            }
            let args = event.get("args");
            Some((args.get("arg0").as_f64()?, args.get("arg1").as_f64()?))
        })
        .collect();
    match changes.as_slice() {
        [(from, panel), (back, to)]
            if *from > 0.0 && *panel > 0.0 && from != panel && panel == back && from == to =>
        {
            "confirmed"
        }
        [] => "no focus evidence",
        _ => "incomplete",
    }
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
