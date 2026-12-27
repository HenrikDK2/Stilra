//! Overdraw, commit storm, frame callback and compose rules.

use super::Window;
use crate::diag_stats::{Context, arg, micros};
use crate::json::{Dict, Value};
use crate::num;
use crate::obj;
use crate::py::round;
use crate::rule_text::{
    CALLBACK_OVER_REFRESH, COMMIT_MIN_COUNT, COMPOSE_MIN_CORE_PERCENT, Finding, OVERDRAW_RATIO,
    STORM_OVER_REFRESH, STORM_TOTAL_PER_S, place,
};

use crate::spanmap;

pub fn overdraw(context: &Context, window: &Window, episode: Option<&Value>) -> Vec<Dict> {
    let rows = context.window_instants("frame-paint-area", window.begin, window.end);
    let painted = num::sum(rows.iter().map(|event| arg(event, 1)));
    let damaged = num::sum(rows.iter().map(|event| arg(event, 2)));

    if (rows.len() as f64) < COMMIT_MIN_COUNT || !damaged.truthy() {
        return Vec::new();
    }

    let ratio = painted.f() / damaged.f();

    if ratio < OVERDRAW_RATIO {
        return Vec::new();
    }

    let symptom = format!(
        "{}: painted {:.1} Mpx for {:.1} Mpx of damage ({ratio:.1}x over {} frames)",
        place(episode),
        painted.f() / 1e6,
        damaged.f() / 1e6,
        rows.len(),
    );
    let numbers = obj! {
        "painted_px" => painted,
        "damaged_px" => damaged,
        "ratio" => round(ratio, 2),
        "frames" => rows.len(),
    };

    vec![
        Finding::new("overdraw", 2, 0, symptom, numbers)
            .entries(spanmap::entries(&["damage", "upload"]))
            .episode(episode)
            .make(),
    ]
}

pub fn commit_storm(context: &Context, window: &Window, episode: Option<&Value>) -> Vec<Dict> {
    let stats = window.stats;
    let refresh = context.refresh_hz().filter(|&hz| hz != 0.0);
    let count: i64 = stats.commits.values().map(|row| row.count).sum();
    let total = count as f64 / stats.seconds;
    let mut found = Vec::new();

    for (surface, row) in stats.commits.iter() {
        let rate = row.count as f64 / stats.seconds;
        let Some(hz) = refresh else { continue };

        if rate >= STORM_OVER_REFRESH * hz && row.count as f64 >= COMMIT_MIN_COUNT {
            let who = context.identify(*surface);
            let symptom = format!(
                "{}: {} commits {rate:.0}/s on a {hz:.0} Hz display",
                place(episode),
                who["label"].s()
            );
            let numbers = obj! {
                "commits_per_s" => round(rate, 1),
                "refresh_hz" => hz,
                "total_ms" => round(row.total as f64 / 1e6, 1),
            };

            found.push(
                Finding::new("commit-storm", 2, row.total as f64 / 1e6, symptom, numbers)
                    .culprit(who)
                    .entries(spanmap::entries(&["client-commit", "commit-schedule"]))
                    .episode(episode)
                    .make(),
            );
        }
    }

    if found.is_empty() && total >= STORM_TOTAL_PER_S && stats.seconds >= 1.0 {
        let sum: i64 = stats.commits.values().map(|row| row.total).sum();
        let surfaces = stats.commits.len();
        let symptom = format!(
            "{}: {total:.0} commits/s across {surfaces} surfaces",
            place(episode)
        );
        let numbers = obj! { "commits_per_s" => round(total, 1), "surfaces" => surfaces };
        found.push(
            Finding::new("commit-storm", 2, sum as f64 / 1e6, symptom, numbers)
                .entries(spanmap::entries(&["client-commit"]))
                .episode(episode)
                .make(),
        );
    }

    found
}

pub fn frame_callback_rate(
    context: &Context,
    window: &Window,
    episode: Option<&Value>,
) -> Vec<Dict> {
    let refresh = context.session["outputs"]
        .items()
        .iter()
        .filter_map(|o| o["refresh_mhz"].as_f64())
        .filter(|hz| *hz > 0.)
        .reduce(|a, b| a + b)
        .map(|total| total / 1000.);
    let spans: Vec<&Value> = context
        .window_spans(window.begin, window.end)
        .map(|index| context.spans[index])
        .filter(|span| span["name"].s() == "frame-callbacks")
        .collect();
    let seconds = window.stats.seconds;
    let rate = spans.len() as f64 / seconds;

    let Some(hz) = refresh else { return Vec::new() };

    if seconds < 1.0 || rate < CALLBACK_OVER_REFRESH * hz {
        return Vec::new();
    }

    let cost: i64 = spans.iter().map(|span| micros(&span["dur"])).sum();
    let symptom = format!(
        "{}: frame-callback spans {rate:.0}/s across {hz:.0} Hz of outputs",
        place(episode)
    );
    let numbers = obj! { "callbacks_per_s" => round(rate, 1), "refresh_hz" => hz };
    vec![
        Finding::new(
            "frame-callback-rate",
            2,
            cost as f64 / 1e6,
            symptom,
            numbers,
        )
        .entries(spanmap::entries(&["frame-callbacks"]))
        .episode(episode)
        .make(),
    ]
}

pub fn compose_cost(_context: &Context, window: &Window, episode: Option<&Value>) -> Vec<Dict> {
    let stats = window.stats;
    let Some(stage) = stats.stages.get(&"compose") else {
        return Vec::new();
    };

    let core = (100 * stage.cpu) as f64 / 1e9 / stats.seconds;

    if core < COMPOSE_MIN_CORE_PERCENT {
        return Vec::new();
    }

    let parts: Vec<(&String, i64)> = stats
        .names
        .iter()
        .filter(|(name, _)| {
            spanmap::stage(name) == Some("compose") && spanmap::kind(name) == Some("cpu")
        })
        .map(|(name, &value)| (name, value))
        .collect();
    let Some(&(top, top_ns)) = parts
        .iter()
        .fold(None, |best: Option<&(&String, i64)>, row| match best {
            Some(current) if row.1 <= current.1 => Some(current),
            _ => Some(row),
        })
    else {
        return Vec::new();
    };
    let symptom = format!(
        "{}: compose elapsed self time {core:.0}% of interval, mostly {top} ({:.0} ms), \
         separate waits {:.0} ms. Elapsed time can include blocking",
        place(episode),
        top_ns as f64 / 1e6,
        stage.wait as f64 / 1e6,
    );
    let by_span: Dict = parts
        .iter()
        .map(|(name, value)| ((*name).clone(), Value::Float(round(*value as f64 / 1e6, 1))))
        .collect();
    let numbers = obj! { "core_percent" => round(core, 1), "cpu_ms_by_span" => by_span };

    vec![
        Finding::new("compose-cost", 2, stage.cpu as f64 / 1e6, symptom, numbers)
            .entries(spanmap::entries(&[top.as_str()]))
            .episode(episode)
            .make(),
    ]
}

#[test]
fn callbacks_share_the_output_budget() {
    let events: Vec<_> = (0..120)
        .map(|i| {
            std::rc::Rc::new(
                obj! {"name"=>"frame-callbacks","ph"=>"X","tid"=>1,"ts"=>i*8000,"dur"=>1},
            )
        })
        .collect();
    let session = obj! {"outputs"=>vec![obj!{"refresh_mhz"=>60000};2]};
    let context = Context::new(&events, &Value::Null, &session, &[], &[]);
    let stats = crate::diag_stats::window_stats(&context, 0, 1000000000);
    assert!(
        frame_callback_rate(
            &context,
            &Window {
                begin: 0,
                end: 1000000000,
                stats: &stats
            },
            None
        )
        .is_empty()
    );
}
