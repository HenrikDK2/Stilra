//! Trace parsing and span matching of the focus and launch latency scenarios.

use crate::common::json::Json;
use crate::stage::report::{obj, stats};

const FOCUS_METRICS: [&str; 3] = ["dispatch", "send_frame", "key_frame"];
const LAUNCH_METRICS: [&str; 5] = [
    "dispatch",
    "send_frame",
    "key_spawn",
    "spawn_map",
    "map_frame",
];

/// One injected combo: send time, cutoff (client reaction time) and outcome.
pub struct Trial {
    pub send_ns: i64,
    pub cutoff_ns: i64,
    pub timed_out: bool,
}

pub struct Event {
    pub stamp: i64,
    pub name: String,
    pub arg: String,
}

/// Next whitespace-separated word and the text after the whitespace that follows it.
fn word(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());

    (end > 0).then(|| (&text[..end], text[end..].trim_start()))
}

/// Events of a trace file and the number of malformed lines.
pub fn parse_trace(text: &str) -> (Vec<Event>, usize) {
    let (mut events, mut malformed) = (Vec::new(), 0);

    for line in text.lines() {
        // Newer events carry several words after the name; they stay in `arg`.
        let parsed = word(line).and_then(|(stamp, rest)| {
            let (name, arg) = word(rest)?;

            (!arg.is_empty()).then_some(Event {
                stamp: stamp.parse().ok()?,
                name: name.to_owned(),
                arg: arg.to_owned(),
            })
        });

        match parsed {
            Some(event) => events.push(event),
            None => malformed += 1,
        }
    }

    (events, malformed)
}

/// Events in the disjoint `[send, cutoff)` window of each trial, in file order.
fn bucket_events(events: Vec<Event>, trials: &[Trial]) -> Vec<Vec<Event>> {
    let mut buckets: Vec<Vec<Event>> = trials.iter().map(|_| Vec::new()).collect();

    for event in events {
        let after = trials.partition_point(|trial| trial.send_ns <= event.stamp);

        if let Some(index) = after
            .checked_sub(1)
            .filter(|i| event.stamp < trials[*i].cutoff_ns)
        {
            buckets[index].push(event);
        }
    }

    buckets
}

/// Index of the first matching event after `after`; the name when none matches.
fn find<'a>(
    events: &[Event],
    name: &'a str,
    after: Option<usize>,
    arg: Option<&str>,
) -> Result<usize, &'a str> {
    let first = after.map_or(0, |index| index + 1);

    (first..events.len())
        .find(|index| {
            let event = &events[*index];

            event.name == name && arg.is_none_or(|expected| event.arg == expected)
        })
        .ok_or(name)
}

type Spans = Vec<(&'static str, Vec<i64>)>;

fn push(spans: &mut Spans, name: &str, value: i64) {
    if let Some((_, values)) = spans.iter_mut().find(|(key, _)| *key == name) {
        values.push(value);
    }
}

/// Append the span durations of one trial; the error names the missing event.
fn record(spans: &mut Spans, trial: &Trial, events: &[Event], focus: bool) -> Result<(), String> {
    let missing = |name: &str| name.to_owned();
    let wanted = if focus { "focus" } else { "terminal" };
    let action = find(events, "action", None, Some(wanted)).map_err(missing)?;
    // The modifier arrives first. The last press before the action triggered it.
    let key_in = events[..action]
        .iter()
        .rposition(|event| {
            event.name == "key_in"
                && event
                    .arg
                    .strip_suffix(":1")
                    .is_some_and(|id| id.parse::<u64>().is_ok())
        })
        .ok_or_else(|| missing("key_in"))?;

    let (spawn, effect) = if focus {
        (
            None,
            find(events, "focus", Some(key_in), None).map_err(missing)?,
        )
    } else {
        let spawn = find(events, "spawn", Some(key_in), None).map_err(missing)?;

        (
            Some(spawn),
            find(events, "map", Some(spawn), None).map_err(missing)?,
        )
    };
    let frame = find(events, "frame", Some(effect), None).map_err(missing)?;
    let stamp = |index: usize| events[index].stamp;

    push(spans, "dispatch", stamp(action) - stamp(key_in));
    push(spans, "send_frame", stamp(frame) - trial.send_ns);

    if let Some(spawn) = spawn {
        push(spans, "key_spawn", stamp(spawn) - stamp(key_in));
        push(spans, "spawn_map", stamp(effect) - stamp(spawn));
        push(spans, "map_frame", stamp(frame) - stamp(effect));
    } else {
        push(spans, "key_frame", stamp(frame) - stamp(key_in));
    }

    Ok(())
}

/// Metrics, failures (in first-seen order), malformed lines and attempts of one run.
pub struct Analysis {
    pub metrics: Json,
    pub failures: Vec<(String, usize)>,
    pub malformed: usize,
    pub attempted: usize,
}

fn count(failures: &mut Vec<(String, usize)>, key: String) {
    match failures.iter_mut().find(|(name, _)| *name == key) {
        Some((_, total)) => *total += 1,
        None => failures.push((key, 1)),
    }
}

/// Match within disjoint `[send, cutoff)` windows, preserving file order.
pub fn analyze(trace: &str, trials: &[Trial], scenario: &str) -> Analysis {
    let (events, malformed) = parse_trace(trace);
    let focus = scenario == "focus";

    let names: &[&'static str] = if focus {
        &FOCUS_METRICS
    } else {
        &LAUNCH_METRICS
    };
    let mut spans: Spans = names.iter().map(|name| (*name, Vec::new())).collect();
    let mut failures = Vec::new();

    for (trial, window) in trials.iter().zip(bucket_events(events, trials)) {
        if trial.timed_out {
            count(&mut failures, "timeout".into());
        } else if window.windows(2).any(|pair| pair[0].stamp > pair[1].stamp) {
            count(&mut failures, "out_of_order".into());
        } else if let Err(name) = record(&mut spans, trial, &window, focus) {
            count(&mut failures, format!("missing_or_misordered_{name}"));
        }
    }

    let summary = |values: &Vec<i64>| stats(&values.iter().map(|v| *v as f64).collect::<Vec<_>>());

    Analysis {
        metrics: obj(spans
            .iter()
            .map(|(name, values)| (*name, summary(values)))
            .collect()),
        failures,
        malformed,
        attempted: trials.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trial(send_ns: i64, cutoff_ns: i64, timed_out: bool) -> Trial {
        Trial {
            send_ns,
            cutoff_ns,
            timed_out,
        }
    }

    const FOCUS_TRACE: &str = "10 key_in 105:1\n12 action focus\n15 focus 3\n20 frame x\n\
        bad\n100 key_in 105:1\n";

    #[test]
    fn focus_spans_and_failures() {
        let trials = [
            trial(5, 50, false),
            trial(60, 90, true),
            trial(95, 200, false),
        ];
        let result = analyze(FOCUS_TRACE, &trials, "focus");

        assert_eq!(result.malformed, 1);
        assert_eq!(result.attempted, 3);
        assert_eq!(
            result.failures,
            [
                ("timeout".to_owned(), 1),
                ("missing_or_misordered_action".to_owned(), 1)
            ]
        );
        let text = result.metrics.write();

        assert!(text.contains(r#""dispatch":{"n":1,"min":2,"p50":2,"p95":2,"p99":2,"max":2}"#));
        assert!(text.contains(r#""send_frame":{"n":1,"min":15,"#));
        assert!(text.contains(r#""key_frame":{"n":1,"min":10,"#));
    }

    #[test]
    fn out_of_order_events_fail_the_trial() {
        let result = analyze(
            "10 key_in 105:1\n9 frame x\n",
            &[trial(5, 50, false)],
            "focus",
        );

        assert_eq!(result.failures, [("out_of_order".to_owned(), 1)]);
    }

    #[test]
    fn two_word_lines_are_malformed() {
        let (events, malformed) = parse_trace("1 frame\n2 frame  a b \nx frame y\n");

        assert_eq!((events.len(), malformed), (1, 2));
        assert_eq!(events[0].arg, "a b ");
    }

    #[test]
    fn action_timing_uses_the_last_press_before_the_action() {
        let events = "10 key_in 5000000001:1\n20 key_in 5000000002:1\n21 focus 7\n24 action focus\n25 key_in 5000000003:0\n30 frame x\n";
        let result = analyze(events, &[trial(1, 40, false)], "focus");
        assert!(result.failures.is_empty(), "{:?}", result.failures);
        assert!(
            result
                .metrics
                .write()
                .contains(r#""dispatch":{"n":1,"min":4,"#)
        );
    }
}
