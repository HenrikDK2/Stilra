//! Report text and raw-run JSON of a scenario run (`print_comparison` and the `runs.json` dump
//! of scripts/bench/bench-ab).

use crate::common::json::Json;
use crate::stage::public as stage;

/// Send-to-frame stats and compositor CPU ns per frame of one measurement.
pub struct Run {
    pub stats: Json,
    pub cpu_ns: f64,
}

/// What the heading line of the report states.
pub struct Heading<'a> {
    pub scenario: &'a str,
    pub size: &'a str,
    pub pairs: usize,
    pub iterations: usize,
    pub effects: bool,
    pub load: bool,
}

fn median(values: &[f64]) -> f64 {
    let mut ordered = values.to_vec();
    ordered.sort_by(f64::total_cmp);
    let middle = ordered.len() / 2;

    if ordered.len() % 2 == 1 {
        ordered[middle]
    } else {
        (ordered[middle - 1] + ordered[middle]) / 2.0
    }
}

fn percentile(run: &Run, name: &str) -> f64 {
    run.stats.get(name).as_f64().unwrap_or(f64::NAN)
}

fn on_off(flag: bool) -> &'static str {
    if flag { "on" } else { "off" }
}

/// Markdown table of median, p99, p99 spread and CPU per side, one line per row.
pub fn comparison(heading: &Heading, labels: &[String], pairs: &[Vec<Run>]) -> String {
    let mut text = format!(
        "{} {}, {} pairs \u{d7} {} frames, effects {}, load {}\n",
        heading.scenario,
        heading.size,
        heading.pairs,
        heading.iterations,
        on_off(heading.effects),
        on_off(heading.load)
    );
    text.push_str("| Side | Source | Median ms | p99 ms | p99 spread ms | wm CPU ms/frame |\n");
    text.push_str("| --- | --- | ---: | ---: | ---: | ---: |\n");

    for ((letter, label), runs) in ["A", "B"].iter().zip(labels).zip(pairs) {
        let tails: Vec<f64> = runs.iter().map(|run| percentile(run, "p99")).collect();
        let medians: Vec<f64> = runs.iter().map(|run| percentile(run, "p50")).collect();
        let cpu: Vec<f64> = runs.iter().map(|run| run.cpu_ns).collect();
        let spread = tails.iter().copied().fold(f64::MIN, f64::max)
            - tails.iter().copied().fold(f64::MAX, f64::min);
        let values = [median(&medians), median(&tails), spread, median(&cpu)];
        let columns: Vec<String> = values.iter().map(|ns| format!("{:.4}", ns / 1e6)).collect();

        text.push_str(&format!(
            "| {letter} | {label} | {} |\n",
            columns.join(" | ")
        ));
    }

    text
}

/// JSON indented by one space per level, like Python's `json.dumps(indent=1)`.
fn indent_one(pretty: &str) -> String {
    let lines: Vec<String> = pretty
        .lines()
        .map(|line| {
            let rest = line.trim_start_matches(' ');
            let spaces = line.len() - rest.len();

            format!("{}{rest}", " ".repeat(spaces / 2))
        })
        .collect();

    lines.join("\n")
}

/// The `runs.json` text: side labels and every run's raw stats and CPU.
pub fn runs_json(labels: &[String], pairs: &[Vec<Run>]) -> String {
    let runs = pairs.iter().map(|side| {
        Json::Arr(
            side.iter()
                .map(|run| {
                    stage::obj(vec![
                        ("stats", run.stats.clone()),
                        ("cpu_ns", Json::Num(run.cpu_ns)),
                    ])
                })
                .collect(),
        )
    });
    let sides = labels.iter().map(|label| Json::Str(label.clone()));
    let document = stage::obj(vec![
        ("sides", Json::Arr(sides.collect())),
        ("runs", Json::Arr(runs.collect())),
    ]);

    indent_one(&stage::pretty(&document))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(p50: f64, p99: f64, cpu_ns: f64) -> Run {
        Run {
            stats: stage::obj(vec![("p50", Json::Num(p50)), ("p99", Json::Num(p99))]),
            cpu_ns,
        }
    }

    #[test]
    fn table_reports_medians_spread_and_cpu_per_side() {
        let heading = Heading {
            scenario: "focus",
            size: "800x600",
            pairs: 2,
            iterations: 100,
            effects: true,
            load: false,
        };

        let pairs = [
            vec![run(1e6, 4e6, 2e6), run(3e6, 6e6, 4e6)],
            vec![run(2e6, 5e6, 1e6)],
        ];
        let labels = ["/a/wm".to_owned(), "abc123".to_owned()];

        assert_eq!(
            comparison(&heading, &labels, &pairs),
            "focus 800x600, 2 pairs \u{d7} 100 frames, effects on, load off\n\
             | Side | Source | Median ms | p99 ms | p99 spread ms | wm CPU ms/frame |\n\
             | --- | --- | ---: | ---: | ---: | ---: |\n\
             | A | /a/wm | 2.0000 | 5.0000 | 2.0000 | 3.0000 |\n\
             | B | abc123 | 2.0000 | 5.0000 | 0.0000 | 1.0000 |\n"
        );
    }

    #[test]
    fn median_averages_the_middle_pair_of_an_even_count() {
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
        assert_eq!(median(&[5.0, 1.0, 3.0]), 3.0);
    }

    #[test]
    fn runs_json_indents_one_space_per_level() {
        let pairs = [vec![run(1.0, 2.0, 3.0)], vec![]];
        let text = runs_json(&["a".to_owned(), "b".to_owned()], &pairs);

        assert!(text.starts_with("{\n \"sides\": [\n  \"a\",\n  \"b\"\n ],\n \"runs\": [\n  [\n"));
        assert!(text.contains("\n    \"cpu_ns\": 3\n"));
    }
}
