//! Output of the RAM bench: one JSON line per scenario (the keys of the retired
//! `bench_ram.py`) and a per-phase table.

use crate::ram_proc::Row;
use std::fmt::Write;

/// One sampled phase: rows right after the trigger and after the compositor settled.
pub struct Phase {
    pub name: &'static str,
    pub active: Vec<Row>,
    pub settled: Vec<Row>,
    /// Timing keys such as `session_ready_ns`.
    pub timings: Vec<(&'static str, u128)>,
}

/// One finished scenario.
pub struct Scenario {
    pub pair: usize,
    pub size: String,
    pub renderer: &'static str,
    pub version: String,
    pub binaries: String,
    pub greeter_only: bool,
    pub phases: Vec<Phase>,
    pub peaks: Vec<Row>,
    pub started_at_ns: u128,
    pub finished_at_ns: u128,
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");

    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            control if (control as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", control as u32);
            }
            other => out.push(other),
        }
    }

    out.push('"');

    out
}

fn row_json(row: &Row, peak: bool) -> String {
    let arguments: Vec<String> = row.arguments.iter().map(|arg| quote(arg)).collect();
    let mut out = format!(
        "{{\"pid\":{},\"name\":{},\"arguments\":[{}]",
        row.pid,
        quote(&row.name),
        arguments.join(",")
    );

    if !peak {
        let _ = write!(out, ",\"state\":{}", quote(&row.state));
    }

    if row.smaps_denied {
        let _ = write!(
            out,
            ",\"rss\":{},\"peak_rss\":{},\"smaps\":\"permission denied\"}}",
            row.rss, row.peak_rss
        );
        return out;
    }

    let _ = write!(
        out,
        ",\"pss\":{},\"private_dirty\":{},\"uss\":{},\"rss\":{},\"peak_rss\":{}",
        row.pss, row.private_dirty, row.uss, row.rss, row.peak_rss
    );

    if !peak {
        let _ = write!(
            out,
            ",\"anon_pss\":{},\"file_pss\":{},\"shmem_pss\":{},\"heap_pss\":{},\"drm_fdinfo\":{{}}",
            row.anon_pss, row.file_pss, row.shmem_pss, row.heap_pss
        );
    }

    out.push('}');

    out
}

fn rows_json(rows: &[Row], peak: bool) -> String {
    let items: Vec<String> = rows.iter().map(|row| row_json(row, peak)).collect();

    format!("[{}]", items.join(","))
}

fn phase_json(phase: &Phase) -> String {
    let mut out = format!(
        "{{\"phase\":{},\"active\":{}",
        quote(phase.name),
        rows_json(&phase.active, false)
    );

    if !phase.settled.is_empty() {
        let _ = write!(out, ",\"settled\":{}", rows_json(&phase.settled, false));
    }

    for (key, value) in &phase.timings {
        let _ = write!(out, ",\"{key}\":{value}");
    }

    out.push('}');

    out
}

/// The scenario as one JSON object on one line.
pub fn json(scenario: &Scenario) -> String {
    let phases: Vec<String> = scenario.phases.iter().map(phase_json).collect();
    let mut out = format!(
        "{{\"pair\":{},\"size\":{},\"renderer\":{},\"version\":{},\"binaries\":{}",
        scenario.pair,
        quote(&scenario.size),
        quote(scenario.renderer),
        quote(&scenario.version),
        quote(&scenario.binaries)
    );

    if scenario.greeter_only {
        out.push_str(",\"greeter_only\":true");
    }

    let _ = write!(
        out,
        ",\"rows\":[{}],\"peaks\":{},\"started_at_ns\":{},\"finished_at_ns\":{}}}",
        phases.join(","),
        rows_json(&scenario.peaks, true),
        scenario.started_at_ns,
        scenario.finished_at_ns
    );

    out
}

/// Sum of PSS over rows, in MiB.
fn mib(rows: &[Row], pick: fn(&Row) -> u64) -> f64 {
    rows.iter().map(pick).sum::<u64>() as f64 / 1024.0
}

/// Per-phase totals of one scenario: processes, PSS, USS, RSS (MiB, settled rows when present).
pub fn table(scenario: &Scenario) -> String {
    let mut out = format!(
        "{} {} {} pair {}\n{:<16} {:>5} {:>9} {:>9} {:>9} {:>9}\n",
        scenario.version,
        scenario.size,
        scenario.renderer,
        scenario.pair,
        "phase",
        "procs",
        "pss MiB",
        "uss MiB",
        "rss MiB",
        "wm pss"
    );

    for phase in &scenario.phases {
        let rows = if phase.settled.is_empty() {
            &phase.active
        } else {
            &phase.settled
        };
        let wm: Vec<&Row> = rows.iter().filter(|row| row.name == "wm").collect();
        let wm_pss: u64 = wm.iter().map(|row| row.pss).sum();
        let _ = writeln!(
            out,
            "{:<16} {:>5} {:>9.1} {:>9.1} {:>9.1} {:>9.1}",
            phase.name,
            rows.len(),
            mib(rows, |row| row.pss),
            mib(rows, |row| row.uss),
            mib(rows, |row| row.rss),
            wm_pss as f64 / 1024.0
        );
    }

    out
}

/// Old bench states the Rust harness cannot boot; printed with every run.
pub const NOT_MEASURED: &[&str] = &[
    "phase portal-shortcuts (xdg-desktop-portal is not in the dev shell; \
     journey_portal*.rs drive the Request flow in-process, tier 1)",
    "phase screenshot-clipboard (needs rail pointer selection and a wl-paste watcher; \
     only the editor map is measured)",
    "idle timings polkit_registered_ns, wallpaper_map_ns, watcher times; \
     --watchers, --slideshow",
    "greeter --pixels --redraws --photo variants",
    "drm_fdinfo (always {}: lavapipe opens no DRM client)",
];
