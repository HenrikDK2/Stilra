//! Call structure of a ledger: calls with the events they first see, turns, cache breaks, prices.
//!
//! A call's context (input + cache read + cache write) is everything resident: the fixed prefix
//! (or the compaction summary) plus every event since. Events between two calls are what the
//! second call sees first; it writes them to the cache unless the cache broke.

use super::ledger_row::Row;
use crate::common::rx::re;
use std::collections::BTreeMap;

/// USD per million tokens: input, output, cache read. Cache writes cost input x 2 (1 h TTL) or
/// x 1.25 (5 min TTL); OpenAI has no write charge and bills cached input at the read price.
/// Opus/Sonnet reproduce get_session cost_usd of Phase 1 within 2 %; Fable is assumed equal to
/// Opus and Haiku/GPT are list prices, all three unverified.
const PRICES: [(&str, [f64; 3]); 5] = [
    ("opus", [4.0, 20.0, 0.20]),
    ("fable", [4.0, 20.0, 0.20]),
    ("sonnet", [2.0, 10.0, 0.10]),
    ("haiku", [1.0, 5.0, 0.10]),
    ("gpt", [1.25, 10.0, 0.125]),
];
const WRITE_1H: f64 = 2.0;
const WRITE_5M: f64 = 1.25;
pub const BYTES_PER_TOKEN: f64 = 3.7;
const BREAK_SHARE: f64 = 0.5;
const COMPACT_DROP: f64 = 0.6;
const MCP: &str = "mcp__claude-code-remote__";

pub fn family(model: &str) -> &'static str {
    for (name, _) in PRICES {
        if model.contains(name) {
            return name;
        }
    }

    if re(r"gpt|codex|o\d").is_match(model) {
        "gpt"
    } else {
        "sonnet"
    }
}

pub fn short(name: &str) -> &str {
    let name = if name.is_empty() { "?" } else { name };

    name.strip_prefix(MCP).unwrap_or(name)
}

/// Resident source of an event (what it is, not what it says).
pub fn label(row: &Row) -> String {
    match row.kind.as_str() {
        "tool_result" if row.cls == "refusal" => format!("refusal:{}", short(&row.name)),
        "tool_result" => {
            let shell = ["Bash", "shell", "exec_command"].contains(&row.name.as_str());

            let detail = if !row.cls.is_empty() && shell {
                format!(":{}", row.cls)
            } else {
                String::new()
            };

            format!("result:{}{detail}", short(&row.name))
        }
        "tool_use" => format!("input:{}", short(&row.name)),
        "call" => "own text".into(),
        "reminder" | "hook" => {
            let name = [&row.name, &row.cls]
                .into_iter()
                .find(|text| !text.is_empty());

            format!("{}:{}", row.kind, name.map_or("?", String::as_str))
        }
        "user" => "user message".into(),
        other => other.into(),
    }
}

#[derive(Clone, Debug)]
pub struct Call {
    pub row: Row,
    pub events: Vec<Row>,
    pub index: usize,
    pub gap: f64,
    pub latency: f64,
    pub compacted: bool,
    pub cause: String,
    pub trigger: String,
    pub turn: usize,
}

/// Cost of one call; overrides let the replay price changed usage.
pub fn usd(row: &Row, read: Option<f64>, write: Option<f64>, output: Option<f64>) -> f64 {
    let [input_price, output_price, read_price] = PRICES
        .iter()
        .find(|(name, _)| *name == family(&row.model))
        .map_or([0.0; 3], |p| p.1);
    let read = read.unwrap_or(row.cache_read as f64);
    let write = write.unwrap_or(row.cache_write as f64);
    let output = output.unwrap_or(row.output as f64);

    let share_1h = if row.cache_write == 0 {
        1.0
    } else {
        row.write_1h as f64 / row.cache_write as f64
    };
    let mut write_price = input_price * (WRITE_1H * share_1h + WRITE_5M * (1.0 - share_1h));

    if family(&row.model) == "gpt" {
        write_price = input_price;
    }

    (row.input as f64 * input_price
        + output * output_price
        + read * read_price
        + write * write_price)
        / 1e6
}

pub fn cost(row: &Row) -> f64 {
    usd(row, None, None, None)
}

fn ttl(row: &Row) -> f64 {
    if row.write_1h != 0 || family(&row.model) == "gpt" {
        3600.0
    } else {
        300.0
    }
}

/// Session id -> calls, in order of first appearance; events before the first call belong to it.
pub fn walk(rows: &[Row]) -> Vec<(String, Vec<Call>)> {
    let mut sessions: Vec<(String, Vec<Row>)> = Vec::new();

    for row in rows {
        match sessions.iter().position(|(name, _)| *name == row.session) {
            Some(at) => sessions[at].1.push(row.clone()),
            None => sessions.push((row.session.clone(), vec![row.clone()])),
        }
    }

    sessions
        .into_iter()
        .map(|(name, items)| (name, calls_of(items)))
        .collect()
}

fn calls_of(rows: Vec<Row>) -> Vec<Call> {
    let (mut calls, mut pending, mut last_ts, mut turn) =
        (Vec::<Call>::new(), Vec::<Row>::new(), 0.0, 0);

    for row in rows {
        if row.kind != "call" {
            last_ts = row.ts;
            pending.push(row);
            continue;
        }

        let events = std::mem::take(&mut pending);
        let compact_marked = events.iter().any(|event| event.kind == "compact");
        let starts: Vec<&Row> = events
            .iter()
            .filter(|event| ["user", "notification", "hook"].contains(&event.kind.as_str()))
            .collect();
        let previous = calls.last();
        let mut call = Call {
            row: row.clone(),
            index: calls.len(),
            latency: if last_ts == 0.0 {
                0.0
            } else {
                (row.ts - last_ts).max(0.0)
            },
            compacted: compact_marked,
            gap: 0.0,
            cause: String::new(),
            trigger: String::new(),
            turn: 0,
            events: Vec::new(),
        };

        if let Some(prev) = previous {
            call.gap = row.ts - prev.row.ts;
            let prev_context = prev.row.context() as f64;
            call.compacted |=
                prev_context > 100_000.0 && (row.context() as f64) < COMPACT_DROP * prev_context;
        }

        call.cause = cause_of(&call, previous);

        if previous.is_none() || !starts.is_empty() || call.compacted {
            turn += 1;
            call.trigger = trigger_of(&starts, &row);
        } else {
            call.trigger = previous.map_or(String::new(), |prev| prev.trigger.clone());
        }

        call.turn = turn;
        call.events = events;
        pending = if row.bytes != 0 {
            vec![row.clone()]
        } else {
            Vec::new()
        };
        last_ts = row.ts;
        calls.push(call);
    }

    calls
}

fn cause_of(call: &Call, previous: Option<&Call>) -> String {
    let row = &call.row;
    let uncached = (row.context() - row.cache_read) as f64;

    let Some(prev) = previous else {
        return "session start".into();
    };

    if row.context() < 10_000 || uncached < BREAK_SHARE * row.context() as f64 {
        return String::new();
    }

    if call.compacted {
        return "compaction".into();
    }

    if call.gap > ttl(row) {
        return "ttl expiry".into();
    }

    if prev.row.model != row.model {
        return "model switch".into();
    }

    "prefix change".into()
}

fn trigger_of(starts: &[&Row], row: &Row) -> String {
    if starts.iter().any(|event| event.kind == "notification") || row.name == "ReadNotifications" {
        return "notification".into();
    }

    if starts
        .iter()
        .any(|event| event.kind == "user" && event.bytes != 0)
    {
        return "user message".into();
    }

    match starts.first() {
        Some(start) => {
            let name = [&start.name, &start.cls]
                .into_iter()
                .find(|text| !text.is_empty());

            format!("hook:{}", name.map_or("?", String::as_str))
        }
        None => "continuation".into(),
    }
}

/// (source, bytes, measured new tokens, ts) of a step whose only new content is one result.
pub type Step = (String, f64, f64, f64);

/// Steps whose only new content is one result of at least 1000 bytes.
///
/// New tokens at call j = cache write + input of j minus the output of call j-1 (its text,
/// thinking and tool input, written at j as well).
pub fn isolated_steps(calls: &[Call]) -> Vec<Step> {
    let mut steps = Vec::new();

    for pair in calls.windows(2) {
        let (prev, call) = (&pair[0], &pair[1]);
        let results: Vec<&Row> = call
            .events
            .iter()
            .filter(|event| event.kind == "tool_result")
            .collect();
        let others = call
            .events
            .iter()
            .any(|event| !["tool_result", "tool_use", "call"].contains(&event.kind.as_str()));

        if !call.cause.is_empty()
            || call.compacted
            || others
            || results.len() != 1
            || results[0].bytes < 1000
        {
            continue;
        }

        let measured = call.row.cache_write + call.row.input - prev.row.output;

        if measured > 0 {
            steps.push((
                label(results[0]),
                results[0].bytes as f64,
                measured as f64,
                call.row.ts,
            ));
        }
    }

    steps
}

pub fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;

    if sorted.len() % 2 == 1 {
        sorted[middle]
    } else {
        (sorted[middle - 1] + sorted[middle]) / 2.0
    }
}

pub type Ratios = BTreeMap<String, f64>;

/// Bytes/token per source (>= 5 steps), '*' for other results; prose sources keep 3.7.
pub fn fit_ratios(steps: &[Step]) -> Ratios {
    let mut by_source: Vec<(String, Vec<f64>)> = Vec::new();

    for (source, size, measured, _) in steps {
        match by_source.iter_mut().find(|(name, _)| name == source) {
            Some(slot) => slot.1.push(size / measured),
            None => by_source.push((source.clone(), vec![size / measured])),
        }
    }

    let mut ratios: Ratios = by_source
        .iter()
        .filter(|(_, values)| values.len() >= 5)
        .map(|(name, values)| (name.clone(), median(values)))
        .collect();
    let every: Vec<f64> = steps
        .iter()
        .map(|(_, size, measured, _)| size / measured)
        .collect();
    ratios.insert(
        "*".into(),
        if every.len() >= 5 {
            median(&every)
        } else {
            BYTES_PER_TOKEN
        },
    );

    ratios
}

/// Tokens of an event (or of `size` bytes of it) under fitted ratios.
pub fn tokens_of(event: &Row, ratios: &Ratios, size: Option<f64>) -> f64 {
    let size = size.unwrap_or(event.bytes as f64);
    let source = label(event);
    let star = ratios.get("*").copied().unwrap_or(BYTES_PER_TOKEN);

    let default = if source.starts_with("result:") {
        star
    } else {
        BYTES_PER_TOKEN
    };

    size / ratios.get(&source).copied().unwrap_or(default)
}
