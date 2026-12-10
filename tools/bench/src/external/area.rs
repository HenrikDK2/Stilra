//! Rows of the `swipe`, `files` and `panel` areas for the stage-2 report
//! (port of scripts/bench/bench_area_apps.py).

use super::files::suite;
use super::number;
use super::panel;
use super::swipe::{self, Cell};
use super::thumbs;
use crate::common::Result;
use crate::common::json::Json;
use crate::stage::public::{NARROW, OUTPUT_SIZES, WIDE, obj, stats, text};
use std::path::Path;

/// What one adapter call measures.
pub struct Request<'a> {
    pub release: &'a Path,
    pub renderers: &'a [&'a str],
    pub count: usize,
    pub repeats: usize,
    pub full: bool,
    pub area: &'a str,
    pub first: usize,
    pub sizes: &'a [String],
}

fn nums(value: &Json) -> Vec<f64> {
    value.items().iter().filter_map(Json::as_f64).collect()
}

/// A row with `area` appended, as the Python adapter did for streamed rows.
fn tagged(row: Json, run: usize, area: &str) -> Json {
    let Json::Obj(mut fields) = row else {
        return row;
    };

    match fields.iter_mut().find(|(key, _)| key == "run") {
        Some(slot) => slot.1 = number(run as f64),
        None => fields.push(("run".to_owned(), number(run as f64))),
    }

    fields.push(("area".to_owned(), text(area)));

    Json::Obj(fields)
}

/// The output sizes kept by the `--size` filter, in their listed order.
fn kept(request: &Request, listed: &[&'static str]) -> Vec<&'static str> {
    listed
        .iter()
        .copied()
        .filter(|size| request.sizes.is_empty() || request.sizes.iter().any(|s| s == size))
        .collect()
}

fn swipe_rows(request: &Request, run: usize) -> Result<Vec<Json>> {
    let wm = request.release.join("wm");

    let (sizes, renderers): (Vec<&str>, Vec<&str>) = if request.full {
        (kept(request, &OUTPUT_SIZES), request.renderers.to_vec())
    } else {
        (vec![WIDE], vec!["software"])
    };
    let mut rows = Vec::new();

    for size in &sizes {
        for renderer in &renderers {
            let cell = Cell {
                release: request.release,
                wm: &wm,
                size,
                renderer,
                samples: request.count,
                run: 1,
            };

            for row in swipe::measure(&cell)? {
                rows.push(tagged(row, run, "swipe"));
            }
        }
    }

    Ok(rows)
}

fn check_samples(operation: &str, samples: &[f64], count: usize) -> Result<()> {
    if samples.len() != count {
        return Err(format!("{operation}: wrong sample count"));
    }

    Ok(())
}

/// Optional resource fields of the first row of a mode.
struct Resources {
    rss: Json,
    pss: Json,
    wakeups: Json,
}

fn mode_row(
    request: &Request,
    place: (&str, usize),
    label: (&str, &str),
    samples: &[f64],
    cpu: Json,
    resources: Option<&Resources>,
) -> Result<Json> {
    let (operation, mode) = label;
    let (size, run) = place;
    check_samples(operation, samples, request.count)?;
    let none = Resources {
        rss: Json::Null,
        pss: Json::Null,
        wakeups: Json::Null,
    };

    let given = resources.unwrap_or(&none);

    Ok(obj(vec![
        ("area", text(request.area)),
        ("size", text(size)),
        ("renderer", text("software")),
        ("effects", text("off")),
        ("run", number(run as f64)),
        ("gpu_ns", Json::Null),
        ("operation", text(&format!("{operation} ({mode})"))),
        ("latency_ns", stats(samples)),
        ("cpu_ns", cpu),
        ("rss_kib", given.rss.clone()),
        ("pss_kib", given.pss.clone()),
        ("wakeups", given.wakeups.clone()),
    ]))
}

fn with_checksum(row: Json, checksum: &Json) -> Json {
    let Json::Obj(mut fields) = row else {
        return row;
    };

    fields.push(("checksum".to_owned(), checksum.clone()));

    Json::Obj(fields)
}

fn files_mode_rows(request: &Request, size: &str, mode: &str, run: usize) -> Result<Vec<Json>> {
    let values = suite(request.release, size, mode, request.count)?;
    let to_ns = |millis: f64| (millis * 1_000_000.0).round();
    let scroll: Vec<f64> = nums(values.get("scroll")).into_iter().map(to_ns).collect();
    let total = |key: &str| to_ns(nums(values.get(key)).iter().sum());
    let resources = Resources {
        rss: values.get("rss").clone(),
        pss: values.get("pss").clone(),
        wakeups: values.get("wakeups").clone(),
    };

    let first = mode_row(
        request,
        (size, run),
        ("Files scroll", mode),
        &scroll,
        number(total("cpu")),
        Some(&resources),
    )?;
    let present = nums(values.get("present"));
    let second = mode_row(
        request,
        (size, run),
        ("Files scroll input to present", mode),
        &present,
        number(total("wm_cpu")),
        None,
    )?;

    Ok(vec![with_checksum(first, values.get("checksum")), second])
}

fn thumbnail_rows(request: &Request, size: &str, run: usize) -> Result<Vec<Json>> {
    let mut rows = Vec::new();

    for report in thumbs::reports(request.release, Some(size))? {
        let cache = report.get("cache").as_str().unwrap_or_default().to_owned();
        let millis = report.get("client_cpu_ms").as_f64().unwrap_or(0.0);
        let wakeups = report.get("idle_switches_per_sec").as_f64().unwrap_or(0.0);
        rows.push(obj(vec![
            (
                "operation",
                text(&format!("Files thumbnail decode ({cache})")),
            ),
            ("area", text("files")),
            ("size", text(size)),
            ("renderer", text("software")),
            ("effects", text("off")),
            ("run", number(run as f64)),
            ("latency_ns", stats(&nums(report.get("samples")))),
            ("presented_fill_ms", report.get("presented_fill_ms").clone()),
            ("checksum", report.get("checksum").clone()),
            ("cpu_ns", number((millis * 1_000_000.0).round())),
            ("pss_kib", report.get("client_pss_kib").clone()),
            ("rss_kib", Json::Null),
            ("wakeups", number(wakeups.round())),
            ("gpu_ns", Json::Null),
        ]));
    }

    Ok(rows)
}

fn files_rows(request: &Request, run: usize) -> Result<Vec<Json>> {
    let listed: &[&'static str] = if request.full {
        &[NARROW, WIDE]
    } else {
        &[NARROW]
    };
    let mut sizes = kept(request, listed);

    if sizes.is_empty() {
        sizes = kept(request, &OUTPUT_SIZES);
    }

    let modes: &[&str] = if request.full {
        &["viewport", "redraw", "copy", "reuse"]
    } else {
        &["viewport"]
    };
    let mut rows = Vec::new();

    for size in sizes {
        let mut sums: Vec<(String, String)> = Vec::new();

        for mode in modes {
            for row in files_mode_rows(request, size, mode, run)? {
                if let Some(sum) = row.get("checksum").as_str() {
                    sums.push(((*mode).to_owned(), sum.to_owned()));
                }

                rows.push(row);
            }
        }

        if sums.len() != modes.len() || sums.iter().any(|(_, sum)| *sum != sums[0].1) {
            return Err(format!(
                "{size}: Files scroll pixels differ by mode: {sums:?}"
            ));
        }

        rows.extend(thumbnail_rows(request, size, run)?);
    }

    Ok(rows)
}

fn panel_mode_rows(request: &Request, size: &str, mode: &str, run: usize) -> Result<Vec<Json>> {
    let values = panel::suite(request.release, size, mode == "services", request.count)?;
    let ns = |key: &str| nums(values.get(key));
    let total = |key: &str| values.get(key).clone();
    let resources = Resources {
        rss: values.get("rss").clone(),
        pss: values.get("pss").clone(),
        wakeups: values.get("wakeups").clone(),
    };

    let row = |operation: &str, key: &str, cpu: Json, with: Option<&Resources>| {
        mode_row(request, (size, run), (operation, mode), &ns(key), cpu, with)
    };

    Ok(vec![
        row(
            "Panel hover redraw",
            "redraw",
            total("cpu"),
            Some(&resources),
        )?,
        row(
            "Panel drawer open",
            "drawer_open",
            total("drawer_cpu"),
            None,
        )?,
        row("Panel drawer close", "drawer_close", Json::Null, None)?,
        row("Panel tooltip open", "popup", total("popup_cpu"), None)?,
        row("Panel tooltip close", "popup_close", Json::Null, None)?,
    ])
}

fn panel_rows(request: &Request, run: usize) -> Result<Vec<Json>> {
    let listed: &[&'static str] = if request.full {
        &[NARROW, WIDE]
    } else {
        &[NARROW]
    };
    let mut sizes = kept(request, listed);

    if sizes.is_empty() {
        sizes = kept(request, &OUTPUT_SIZES);
    }

    let modes: &[&str] = if request.full {
        &["stock", "services"]
    } else {
        &["stock"]
    };
    let mut rows = Vec::new();

    for size in sizes {
        for mode in modes {
            rows.extend(panel_mode_rows(request, size, mode, run)?);
        }
    }

    Ok(rows)
}

/// Every row of the area for repeats `first..=repeats`.
pub fn app_rows(request: &Request) -> Result<Vec<Json>> {
    let mut rows = Vec::new();

    for run in request.first..=request.repeats {
        rows.extend(match request.area {
            "swipe" => swipe_rows(request, run)?,
            "files" => files_rows(request, run)?,
            "panel" => panel_rows(request, run)?,
            other => return Err(format!("area {other} is not ported")),
        });
    }

    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streamed_rows_get_the_run_and_the_area() {
        let row = obj(vec![("run", number(1.0)), ("operation", text("Swipe"))]);

        assert_eq!(
            tagged(row, 3, "swipe").write(),
            r#"{"run":3,"operation":"Swipe","area":"swipe"}"#
        );
    }

    #[test]
    fn mode_rows_reject_a_wrong_sample_count() {
        let request = Request {
            release: Path::new("."),
            renderers: &[],
            count: 2,
            repeats: 1,
            full: false,
            area: "files",
            first: 1,
            sizes: &[],
        };

        let label = ("Files scroll", "viewport");

        assert!(mode_row(&request, (NARROW, 1), label, &[1.0], Json::Null, None).is_err());
    }
}
