//! Rows of one swipe cell from its trace (the summary half of bench_swipe.py).

use super::number;
use super::swipe::{Cell, PERIOD, Trace};
use crate::common::Result;
use crate::common::json::Json;
use crate::stage::public::{obj, stats, text};

fn column(rows: &Trace, event: &str, at: usize) -> Vec<f64> {
    rows.iter()
        .filter(|row| row.get(1).is_some_and(|name| name == event))
        .filter_map(|row| row.get(at)?.parse().ok())
        .collect()
}

pub fn summarize(trace: &Trace, resources: &[(String, Json)], cell: &Cell) -> Result<Vec<Json>> {
    let samples = cell.samples;
    let frames = column(trace, "frame", 0);
    let gaps: Vec<f64> = frames
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .take(samples)
        .collect();
    let compose: Vec<f64> = column(trace, "compose-ns", 2)
        .into_iter()
        .take(samples)
        .collect();
    let gpu: Vec<f64> = column(trace, "gpu-compose-ns", 2)
        .into_iter()
        .take(samples)
        .collect();

    if gaps.len() != samples || compose.len() != samples {
        return Err(format!(
            "swipe samples: {} {} {} {}: gaps {} compose {}",
            cell.size,
            cell.renderer,
            samples,
            frames.len(),
            gaps.len(),
            compose.len()
        ));
    }

    if cell.renderer == "vulkan" && gpu.len() != samples {
        return Err(format!(
            "swipe gpu samples: {} {} {}",
            cell.size,
            cell.renderer,
            gpu.len()
        ));
    }

    let missed: i64 = gaps
        .iter()
        .map(|gap| ((*gap as i64 + PERIOD as i64 / 2) / PERIOD as i64 - 1).max(0))
        .sum();
    let common = |operation: &str| -> Vec<(&str, Json)> {
        vec![
            ("size", text(cell.size)),
            ("renderer", text(cell.renderer)),
            ("effects", text("default")),
            ("run", number(cell.run as f64)),
            ("operation", text(operation)),
        ]
    };

    // Resource totals belong to only one row, so the round counts them once.
    let latency_only: Vec<(String, Json)> = resources
        .iter()
        .map(|(key, _)| {
            let value = if key == "gpu_ns" {
                Json::Null
            } else {
                number(0.0)
            };

            (key.clone(), value)
        })
        .collect();
    let cpu = resources
        .iter()
        .find(|(key, _)| key == "cpu_ns")
        .and_then(|(_, value)| value.as_f64())
        .unwrap_or(0.0);
    let build =
        |operation: &str, values: &[f64], extra: Vec<(&str, Json)>, tail: &[(String, Json)]| {
            let mut fields = common(operation);
            fields.push(("latency_ns", stats(values)));
            fields.extend(extra);
            let Json::Obj(mut row) = obj(fields) else {
                return Json::Null;
            };

            row.extend(tail.iter().cloned());

            Json::Obj(row)
        };
    let per_frame = (cpu / frames.len() as f64).floor();
    let mut rows = vec![
        build(
            "Swipe compose",
            &compose,
            vec![("cpu_ns_per_frame", number(per_frame))],
            resources,
        ),
        build(
            "Swipe frame gap",
            &gaps,
            vec![("missed", number(missed as f64))],
            &latency_only,
        ),
    ];

    if !gpu.is_empty() {
        rows.push(build(
            "Swipe record to fence",
            &gpu,
            Vec::new(),
            &latency_only,
        ));
    }

    Ok(rows)
}
