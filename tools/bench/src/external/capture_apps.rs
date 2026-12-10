//! The share-real and screenshot rows of the `capture` area (port of `capture_app_rows` of
//! scripts/bench/bench_area_apps.py): each driver is this tool run as a child process.

use super::area::Request;
use crate::common::Result;
use crate::common::json::Json;
use crate::stage::public::OUTPUT_SIZES;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

const DRIVERS: [&str; 2] = ["share-real", "bench-screenshot"];
const EMPTY: [&str; 4] = ["cpu_ns", "pss_kib", "rss_kib", "wakeups"];

/// One streamed driver row with the cell fields of the report appended.
fn cell_row(row: &Json, run: usize, size: &str, renderer: &str) -> Json {
    let mut fields: Vec<(String, Json)> = EMPTY
        .iter()
        .map(|name| ((*name).to_owned(), Json::Null))
        .collect();
    let extra = [
        ("run", Json::Num(run as f64)),
        ("size", Json::Str(size.to_owned())),
        ("renderer", Json::Str(renderer.to_owned())),
        ("area", Json::Str("capture".to_owned())),
        ("effects", Json::Str("off".to_owned())),
        ("gpu_ns", Json::Null),
    ];

    for (key, value) in row.fields().iter().cloned().chain(
        extra
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value)),
    ) {
        match fields.iter_mut().find(|(name, _)| *name == key) {
            Some(slot) => slot.1 = value,
            None => fields.push((key, value)),
        }
    }

    Json::Obj(fields)
}

fn driver_rows(request: &Request, driver: &str, size: &str, renderer: &str) -> Result<Vec<Json>> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = Command::new(exe)
        .arg(driver)
        .arg(request.release)
        .args(["--suite", size, renderer])
        .arg(request.count.to_string())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{driver}: {e}"))?;
    let stdout = child.stdout.take().ok_or("driver stdout")?;
    let mut rows = Vec::new();

    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|e| format!("{driver}: {e}"))?;
        rows.push(Json::parse(&line)?);
    }

    let status = child.wait().map_err(|e| format!("{driver}: {e}"))?;

    if !status.success() {
        return Err(format!("{driver} --suite {size} {renderer}: {status}"));
    }

    Ok(rows)
}

/// Every share-real and screenshot row of repeats `first..=repeats`.
pub fn capture_app_rows(request: &Request) -> Result<Vec<Json>> {
    let mut rows = Vec::new();

    for run in request.first..=request.repeats {
        for size in OUTPUT_SIZES {
            if !request.sizes.is_empty() && !request.sizes.iter().any(|kept| kept == size) {
                continue;
            }

            for renderer in request.renderers {
                for driver in DRIVERS {
                    for row in driver_rows(request, driver, size, renderer)? {
                        rows.push(cell_row(&row, run, size, renderer));
                    }
                }
            }
        }
    }

    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_fields_override_the_empty_defaults_in_place() {
        let row = Json::parse(r#"{"operation":"Screenshot","pss_kib":12,"samples":[1]}"#).unwrap();

        assert_eq!(
            cell_row(&row, 2, "1920x1080", "software").write(),
            concat!(
                r#"{"cpu_ns":null,"pss_kib":12,"rss_kib":null,"wakeups":null,"#,
                r#""operation":"Screenshot","samples":[1],"run":2,"size":"1920x1080","#,
                r#""renderer":"software","area":"capture","effects":"off","gpu_ns":null}"#
            )
        );
    }
}
