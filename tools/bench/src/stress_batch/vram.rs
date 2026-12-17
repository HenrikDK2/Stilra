//! wm VRAM from the resource sampler ring: the peak over the stress phases and the value at the
//! end of the last phase. The sampler rows are read as text; the tool never links the product.

use crate::common::json::Json;
use crate::stress_compare::Rows;
use std::fs;
use std::path::Path;

fn digits(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    &text[..end]
}

/// Resident VRAM bytes of `pid` in one sampler row, summed over its client counters.
fn vram(line: &str, pid: u64) -> Option<u64> {
    let marker = format!("\"pid\":{pid},");
    let chunk = line
        .split("{\"name\":")
        .find(|chunk| chunk.contains(&marker))?;
    let counters = chunk.split_once("\"gpu_memory_bytes\":{")?.1;
    let counters = &counters[..counters.find('}')?];
    let mut total = None;
    for piece in counters.split("drm-resident-vram\":").skip(1) {
        let bytes: u64 = digits(piece).parse().ok()?;
        total = Some(total.unwrap_or(0u64).saturating_add(bytes));
    }
    total
}

/// `(mono_ns, bytes)` per sampler row with a VRAM counter for `pid`.
fn samples(text: &str, pid: u64) -> Vec<(i64, u64)> {
    text.lines()
        .filter_map(|line| {
            let rest = &line[line.find("\"mono_ns\":")? + 10..];
            Some((digits(rest).parse().ok()?, vram(line, pid)?))
        })
        .collect()
}

/// `(peak, end)` in bytes over the phase windows; None without a sample inside them.
fn summary(samples: &[(i64, u64)], windows: &[(i64, i64)]) -> Option<(u64, u64)> {
    let inside = |at: i64| windows.iter().any(|(s, e)| (*s..=*e).contains(&at));
    let peak = samples
        .iter()
        .filter(|(at, _)| inside(*at))
        .map(|(_, v)| *v)
        .max()?;
    let last = windows.last()?;
    let end = samples
        .iter()
        .rfind(|(at, _)| (last.0..=last.1).contains(at))
        .map_or(peak, |(_, v)| *v);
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
