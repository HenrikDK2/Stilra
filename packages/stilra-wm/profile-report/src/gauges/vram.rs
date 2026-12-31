//! Resident VRAM of one process from the resource sampler rows (`samples.jsonl`), as a peak
//! and an end-of-run value, overall and per phase window.
use std::io::{self, Write};

/// A phase's name and monotonic window, the clock domain of the sampler rows.
pub struct Window<'a> {
    pub name: &'a str,
    pub start_ns: i64,
    pub end_ns: i64,
}

/// VRAM seen in one window: the highest sample and the last one.
#[derive(Debug, PartialEq, Eq)]
pub struct Phase {
    pub name: String,
    pub peak_bytes: Option<u64>,
    pub end_bytes: Option<u64>,
    pub samples: usize,
}

const RESIDENT: &str = "drm-resident-vram\":";

fn digits(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());

    &text[..end]
}

fn number_after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    Some(digits(&text[text.find(key)? + key.len()..]))
}

/// Resident VRAM summed over the `gpu_memory_bytes` counters of `pid` in `line`.
fn process_vram(line: &str, pid: u32) -> Option<u64> {
    let marker = format!("\"pid\":{pid},");
    let chunk = line
        .split("{\"name\":")
        .find(|chunk| chunk.contains(&marker))?;
    let counters = chunk.split_once("\"gpu_memory_bytes\":{")?.1;
    let counters = &counters[..counters.find('}')?];
    let mut total = None;

    for piece in counters.split(RESIDENT).skip(1) {
        let value = digits(piece).parse::<u64>().ok()?;
        total = Some(total.unwrap_or(0u64).saturating_add(value));
    }

    total
}

/// `(mono_ns, resident VRAM bytes)` per sampler row that has a VRAM counter for `pid`.
pub fn parse_samples(jsonl: &str, pid: u32) -> Vec<(i64, u64)> {
    jsonl
        .lines()
        .filter_map(|line| {
            let at = number_after(line, "\"mono_ns\":")?.parse().ok()?;

            Some((at, process_vram(line, pid)?))
        })
        .collect()
}

/// Peak and end per window; a window with no sample reads `None`.
pub fn per_phase(windows: &[Window<'_>], samples: &[(i64, u64)]) -> Vec<Phase> {
    windows
        .iter()
        .map(|window| {
            let inside: Vec<_> = samples
                .iter()
                .filter(|(at, _)| (window.start_ns..=window.end_ns).contains(at))
                .collect();

            Phase {
                name: window.name.to_owned(),
                peak_bytes: inside.iter().map(|(_, bytes)| *bytes).max(),
                end_bytes: inside.last().map(|(_, bytes)| *bytes),
                samples: inside.len(),
            }
        })
        .collect()
}

/// `"vram":{"peak_bytes":…,"end_bytes":…,"samples":…,"phases":[…]}`; unknown is null.
pub fn write(out: &mut impl Write, samples: &[(i64, u64)], phases: &[Phase]) -> io::Result<()> {
    write_with_sim(out, samples, phases, b"")
}

/// [`write`] plus `,"sim":{…}` from `sim` (the renderer's exact allocation accounting, marked
/// simulated; leaves are `vram.sim.*`). An empty `sim` adds nothing.
pub fn write_with_sim(
    out: &mut impl Write,
    samples: &[(i64, u64)],
    phases: &[Phase],
    sim: &[u8],
) -> io::Result<()> {
    let value = |bytes: Option<u64>| bytes.map_or("null".to_owned(), |bytes| bytes.to_string());
    let peak = samples.iter().map(|(_, bytes)| *bytes).max();
    let end = samples.last().map(|(_, bytes)| *bytes);

    write!(
        out,
        r#""vram":{{"peak_bytes":{},"end_bytes":{},"samples":{},"phases":["#,
        value(peak),
        value(end),
        samples.len()
    )?;

    for (index, phase) in phases.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"name":"#)?;
        stilra_trace::profile::json_string(out, &phase.name)?;
        write!(
            out,
            r#","peak_bytes":{},"end_bytes":{},"samples":{}}}"#,
            value(phase.peak_bytes),
            value(phase.end_bytes),
            phase.samples
        )?;
    }

    out.write_all(b"]")?;
    if !sim.is_empty() {
        out.write_all(b",")?;
        out.write_all(sim)?;
    }
    out.write_all(b"}")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    const ROWS: &str = concat!(
        r#"{"mono_ns":100,"processes":[{"name":"wm","pid":7,"gpu_memory_bytes":{"rolling/aggregate/drm-resident-vram":1000},"source":"stilra"},"#,
        r#"{"name":"app","pid":8,"gpu_memory_bytes":{"rolling/aggregate/drm-resident-vram":5},"source":"client"}]}"#,
        "\n",
        r#"{"mono_ns":200,"processes":[{"name":"wm","pid":7,"gpu_memory_bytes":{"rolling/aggregate/drm-resident-vram":4000},"source":"stilra"}]}"#,
        "\n",
        r#"{"mono_ns":300,"processes":[{"name":"wm","pid":7,"gpu_memory_bytes":{"rolling/aggregate/drm-resident-vram":2500},"source":"stilra"}]}"#,
        "\n",
        r#"{"mono_ns":400,"processes":[{"name":"wm","pid":7,"gpu_memory_bytes":{},"source":"stilra"}]}"#,
    );

    #[test]
    fn rows_give_the_wms_own_resident_vram() {
        let samples = parse_samples(ROWS, 7);

        assert_eq!(samples, [(100, 1000), (200, 4000), (300, 2500)]);
        assert_eq!(parse_samples(ROWS, 8), [(100, 5)]);
    }

    #[test]
    fn phases_report_peak_and_end_and_skip_empty_windows() {
        let samples = parse_samples(ROWS, 7);
        let windows = [
            Window {
                name: "spawn",
                start_ns: 0,
                end_ns: 250,
            },
            Window {
                name: "steady",
                start_ns: 250,
                end_ns: 350,
            },
            Window {
                name: "idle",
                start_ns: 500,
                end_ns: 600,
            },
        ];
        let phases = per_phase(&windows, &samples);

        assert_eq!(phases[0].peak_bytes, Some(4000));
        assert_eq!(phases[0].end_bytes, Some(4000));
        assert_eq!(phases[1].peak_bytes, Some(2500));
        assert_eq!(phases[1].end_bytes, Some(2500));
        assert_eq!(phases[2].peak_bytes, None);
        assert_eq!(phases[2].samples, 0);

        let mut out = Vec::new();
        write(&mut out, &samples, &phases).unwrap();
        let text = String::from_utf8(out).unwrap();

        assert!(text.starts_with(r#""vram":{"peak_bytes":4000,"end_bytes":2500,"samples":3"#));
        assert!(text.contains(r#"{"name":"idle","peak_bytes":null,"end_bytes":null,"samples":0}"#));
    }

    #[test]
    fn sim_gauges_nest_inside_the_vram_object() {
        let mut out = Vec::new();
        write_with_sim(&mut out, &[], &[], br#""sim":{"simulated":true}"#).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            r#""vram":{"peak_bytes":null,"end_bytes":null,"samples":0,"phases":[],"sim":{"simulated":true}}"#
        );
    }
}
