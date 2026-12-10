//! Attribution of cache cost to resident sources (`token-ledger audit`).
//!
//! Each call's cache read is split between the fixed prefix (first context of the segment, or the
//! compaction floor) and every event still resident, in proportion to event bytes scaled to the
//! measured context; its cache write goes to the events it sees first, or to the cause when the
//! cache broke; its output to the tool it called. A source's cost is therefore what carrying it
//! costs on every later call. The trigger lens charges every call of a turn to what started it.

use super::ledger_walk::{Call, cost, fit_ratios, isolated_steps, label, short, tokens_of, usd};
use std::collections::HashMap;

/// Map that iterates in insertion order (Python dict order decides ties and float sums).
#[derive(Clone, Default)]
pub struct Table<V> {
    keys: Vec<String>,
    values: HashMap<String, V>,
}

impl<V: Default> Table<V> {
    pub fn slot(&mut self, key: &str) -> &mut V {
        if !self.values.contains_key(key) {
            self.keys.push(key.to_string());
        }

        self.values.entry(key.to_string()).or_default()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.keys.iter().map(|key| (key, &self.values[key]))
    }
}

/// Per key: calls, USD, context tokens.
pub type Lens = Table<(usize, f64, f64)>;

pub struct Attribution {
    /// Source -> (tokens, USD).
    pub sources: Table<(f64, f64)>,
    pub triggers: Lens,
    pub tools: Lens,
}

fn add(table: &mut Table<(f64, f64)>, source: &str, tokens: f64, price_per_million: f64) {
    let slot = table.slot(source);
    slot.0 += tokens;
    slot.1 += tokens * price_per_million / 1e6;
}

fn sum(table: &Table<f64>) -> f64 {
    table.iter().fold(0.0, |total, (_, value)| total + value)
}

/// Where a session's resident context starts: the fixed prefix or the compaction summary.
struct Segment {
    held: Table<f64>,
    floor: Option<f64>,
    floor_src: &'static str,
    fixed: f64,
}

fn charge_lenses(found: &mut Attribution, call: &Call) {
    let row = &call.row;
    let spent = cost(row);

    for (table, key) in [
        (&mut found.triggers, call.trigger.as_str()),
        (&mut found.tools, short(&row.name)),
    ] {
        let slot = table.slot(key);
        *slot = (slot.0 + 1, slot.1 + spent, slot.2 + row.context() as f64);
    }
}

/// Sources the call's cache write is spread over.
fn write_targets(call: &Call, segment: &mut Segment, prefix: f64) -> Vec<(String, f64)> {
    let context = call.row.context() as f64;
    let mut new = Table::<f64>::default();

    for event in &call.events {
        *new.slot(&label(event)) += event.bytes as f64;
    }

    if call.compacted {
        *segment = Segment {
            held: Table::default(),
            floor: None,
            floor_src: "compaction summary",
            ..*segment
        };
    }

    if segment.floor.is_none() {
        segment.floor = Some(context);
        segment.fixed = prefix.min(context);

        return vec![
            ("fixed prefix".into(), segment.fixed),
            (segment.floor_src.into(), context - segment.fixed),
        ];
    }

    for (key, value) in new.iter().filter(|(_, value)| **value > 0.0) {
        *segment.held.slot(key) += value;
    }

    if call.cause.is_empty() {
        new.iter()
            .map(|(key, value)| (key.clone(), *value))
            .collect()
    } else {
        vec![(format!("cache break:{}", call.cause), 1.0)]
    }
}

fn charge_call(found: &mut Attribution, call: &Call, segment: &mut Segment, prefix: f64) {
    let row = &call.row;
    charge_lenses(found, call);
    let target = write_targets(call, segment, prefix);
    let context = row.context() as f64;
    let zero = usd(row, Some(0.0), Some(0.0), Some(0.0));
    let read_price = usd(row, Some(1e6), Some(0.0), Some(0.0)) - zero;
    let write_price = usd(row, Some(0.0), Some(1e6), Some(0.0)) - zero;
    let floor = segment.floor.unwrap_or(context);
    let held_total = sum(&segment.held);
    let scale = (context - floor).max(0.0) / if held_total == 0.0 { 1.0 } else { held_total };
    let share = row.cache_read as f64 / if context == 0.0 { 1.0 } else { context };
    let base = floor.min(context);
    let (fixed, floor_src) = (segment.fixed, segment.floor_src);
    add(
        &mut found.sources,
        "fixed prefix",
        fixed.min(base) * share,
        read_price,
    );
    add(
        &mut found.sources,
        floor_src,
        (base - fixed).max(0.0) * share,
        read_price,
    );

    for (source, size) in segment.held.iter() {
        add(&mut found.sources, source, size * scale * share, read_price);
    }

    let target = if target.is_empty() {
        vec![("unattributed".to_string(), 1.0)]
    } else {
        target
    };
    let whole: f64 = target.iter().map(|(_, size)| size).sum();

    for (source, size) in &target {
        let part = if whole == 0.0 {
            0.0
        } else {
            row.cache_write as f64 * size / whole
        };
        add(&mut found.sources, source, part, write_price);
    }

    let output_price = usd(row, Some(0.0), Some(0.0), Some(1e6)) - zero;
    let output_source = format!("output:{}", short(&row.name));
    add(
        &mut found.sources,
        &output_source,
        row.output as f64,
        output_price,
    );
}

pub fn attribute(sessions: &[(String, Vec<Call>)]) -> Attribution {
    let mut found = Attribution {
        sources: Table::default(),
        triggers: Lens::default(),
        tools: Lens::default(),
    };

    let firsts = sessions.iter().filter_map(|(_, calls)| calls.first());
    let prefix = firsts
        .map(|call| call.row.context())
        .filter(|context| *context >= 5000)
        .min()
        .unwrap_or(0) as f64;

    for (_, calls) in sessions {
        let mut segment = Segment {
            held: Table::default(),
            floor: None,
            floor_src: "start context",
            fixed: 0.0,
        };

        for call in calls {
            charge_call(&mut found, call, &mut segment, prefix);
        }
    }

    found
}

/// Share of resident event tokens re-read on calls more than AGE calls after insertion.
pub fn dead_context(sessions: &[(String, Vec<Call>)], ages: &[usize]) -> Vec<(usize, f64)> {
    let (mut all, mut carried) = (0.0, vec![0.0; ages.len()]);

    for (_, calls) in sessions {
        let ratios = fit_ratios(&isolated_steps(calls));

        for call in calls {
            let end = calls[call.index + 1..]
                .iter()
                .find(|later| later.compacted)
                .map_or(calls.len(), |later| later.index);
            let tokens: f64 = call
                .events
                .iter()
                .map(|event| tokens_of(event, &ratios, None))
                .sum();
            let later = end - call.index;
            all += tokens * later as f64;

            for (slot, age) in carried.iter_mut().zip(ages) {
                *slot += tokens * later.saturating_sub(*age) as f64;
            }
        }
    }

    ages.iter()
        .zip(carried)
        .map(|(age, value)| (*age, value / if all == 0.0 { 1.0 } else { all }))
        .collect()
}
