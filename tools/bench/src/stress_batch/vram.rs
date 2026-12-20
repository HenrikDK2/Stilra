//! wm VRAM from the resource sampler ring: the peak over the stress phases and the value at the
//! latest observation across all phases. The sampler rows are read as text; the tool never links the product.

use crate::common::json::Json;
use crate::stress_compare::Rows;
use std::fs;
use std::path::Path;

/// Sum resident counters from the matching process, independent of nested thread fields.
fn sample(line: &str, pid: u64) -> Option<(i64, u64)> {
    let json = Json::parse(line).ok()?;
    let time = json.get("mono_ns").as_f64()?;
    let process = json
        .get("processes")
        .items()
        .iter()
        .find(|row| row.get("pid").as_f64() == Some(pid as f64))?;
    let mut total = None;
    for (name, value) in process.get("gpu_memory_bytes").fields() {
        if name.rsplit('/').next() == Some("drm-resident-vram") {
            let bytes = value.as_f64()?;
            if !bytes.is_finite() || bytes < 0.0 || bytes.fract() != 0.0 {
                return None;
            }
            total = Some(total.unwrap_or(0u64).checked_add(bytes as u64)?);
        }
    }
    Some((time as i64, total?))
}

fn samples(text: &str, pid: u64) -> Vec<(i64, u64)> {
    text.lines().filter_map(|line| sample(line, pid)).collect()
}

/// `(peak, end)` in bytes over the phase windows; None without a sample inside them.
fn summary(samples: &[(i64, u64)], windows: &[(i64, i64)]) -> Option<(u64, u64)> {
    let inside = |at: i64| windows.iter().any(|(s, e)| (*s..=*e).contains(&at));
    let peak = samples
        .iter()
        .filter(|(at, _)| inside(*at))
        .map(|(_, v)| *v)
        .max()?;
    let end = samples
        .iter()
        .filter(|(at, _)| inside(*at))
        .max_by_key(|(at, _)| *at)?
        .1;
    Some((peak, end))
}

/// Add `vram_peak_mib` and `vram_end_mib` to the wm `all` row when the capture has VRAM samples.
pub fn add(rows: &mut Rows, capture: &Path) {
    let read = |name: &str| fs::read_to_string(capture.join(name)).unwrap_or_default();
    let Ok(json) = Json::parse(&read("stress.phases.json")) else {
        return;
    };
    let Some(pid) = json.get("wm_pid").as_f64() else {
        return;
    };
    let windows: Vec<(i64, i64)> = json
        .get("phases")
        .items()
        .iter()
        .filter_map(|phase| {
            Some((
                phase.get("start_ns").as_f64()? as i64,
                phase.get("end_ns").as_f64()? as i64,
            ))
        })
        .collect();
    let ring = ["samples.jsonl", "profiler.samples.jsonl"]
        .iter()
        .map(|name| read(name))
        .find(|text| !text.is_empty())
        .unwrap_or_default();
    let Some((peak, end)) = summary(&samples(&ring, pid as u64), &windows) else {
        return;
    };
    let entry = rows.entry(("wm".into(), "all".into())).or_default();
    entry.insert("vram_peak_mib", peak as f64 / 1_048_576.0);
    entry.insert("vram_end_mib", end as f64 / 1_048_576.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_threads_do_not_hide_process_counters() {
        let line = r#"{"mono_ns":1,"processes":[{"pid":7,"threads":[{"name":"worker"}],
            "gpu_memory_bytes":{"a/drm-resident-vram":3,"b/drm-resident-vram":4}},
            {"pid":8,"gpu_memory_bytes":{"c/drm-resident-vram":99}}]}"#
            .replace('\n', "");
        assert_eq!(samples(&line, 7), [(1, 7)]);
        assert_eq!(samples(&line, 8), [(1, 99)]);
        assert!(samples(&line, 9).is_empty());
    }

    #[test]
    fn unsampled_last_phase_keeps_the_latest_in_window_value() {
        assert_eq!(
            summary(&[(20, 128), (10, 256), (40, 1000)], &[(0, 30), (50, 60)]),
            Some((256, 128))
        );
    }

    fn row(at: u64, bytes: u64) -> String {
        format!(
            "{{\"mono_ns\":{at},\"processes\":[{{\"name\":\"wm\",\"pid\":7,\"gpu_memory_bytes\":{{\"rolling/aggregate/drm-resident-vram\":{bytes}}}}}]}}\n"
        )
    }

    #[test]
    fn peak_and_end_come_from_samples_inside_the_phases() {
        let text = [
            row(50, 9_000),
            row(100, 1_048_576),
            row(200, 4_194_304),
            row(300, 2_097_152),
            row(900, 8_000_000),
        ]
        .concat();
        let found = samples(&text, 7);

        assert_eq!(found.len(), 5);
        assert_eq!(
            summary(&found, &[(60, 150), (150, 350)]),
            Some((4_194_304, 2_097_152))
        );
        assert_eq!(summary(&found, &[(1000, 2000)]), None);
        assert!(samples(&text, 8).is_empty());
    }

    #[test]
    fn the_capture_gains_two_veto_values() {
        let dir = std::env::temp_dir().join(format!("vram-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("stress.phases.json"),
            "{\"wm_pid\":7,\"phases\":[{\"name\":\"a\",\"start_ns\":0,\"end_ns\":500}]}",
        )
        .unwrap();
        let ring = [row(100, 1 << 20), row(200, 3 << 20), row(300, 2 << 20)].concat();
        fs::write(dir.join("samples.jsonl"), ring).unwrap();
        let mut rows = Rows::new();

        add(&mut rows, &dir);

        let all = &rows[&("wm".to_owned(), "all".to_owned())];
        assert_eq!(all["vram_peak_mib"], 3.0);
        assert_eq!(all["vram_end_mib"], 2.0);
        let _ = fs::remove_dir_all(&dir);
    }
}
