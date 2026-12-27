//! The `stress.md` tables: per-phase wm and peer rows, parsed by header name.

use std::collections::BTreeMap;

/// `(process, phase) -> metric -> value`; wm rows use the process name `wm`.
pub type Rows = BTreeMap<(String, String), BTreeMap<&'static str, f64>>;

/// Names repeated phases apart (`idle`, `idle #2`): a workload may visit one twice, and rows are
/// keyed by name, so the later visit would replace the earlier one and count twice in totals.
#[derive(Default)]
pub struct Visits(BTreeMap<(String, String), usize>);

impl Visits {
    pub fn name(&mut self, process: &str, phase: &str) -> String {
        let key = (process.to_owned(), phase.to_owned());
        let visit = self.0.entry(key).or_default();
        *visit += 1;
        if *visit == 1 {
            phase.to_owned()
        } else {
            format!("{phase} #{visit}")
        }
    }
}

fn number(cell: &str) -> Option<f64> {
    cell.split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

fn cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

fn column(header: &[&str], name: &str) -> Option<usize> {
    header.iter().position(|cell| *cell == name)
}

/// Collect wm CPU, PSS and lag per phase, and peer CPU and wakeups per phase and process.
pub fn parse(markdown: &str) -> Rows {
    let mut rows = Rows::new();
    let mut visits = Visits::default();
    let mut header: Vec<&str> = Vec::new();
    let lines: Vec<&str> = markdown.lines().collect();
    for (index, line) in lines.iter().enumerate().filter(|(_, l)| l.starts_with('|')) {
        let row = cells(line);
        let separator = |text: &str| cells(text).iter().all(|c| c.starts_with(['-', ':']));
        // A header is the row above a separator; any other table clears the previous header.
        if lines
            .get(index + 1)
            .is_some_and(|next| next.starts_with('|') && separator(next))
        {
            header = row;
            continue;
        }
        if separator(line) || header.first() != Some(&"phase") {
            continue;
        }
        let value = |name: &str| column(&header, name).and_then(|i| number(row.get(i)?));
        if let Some(index) = column(&header, "process") {
            let Some(process) = row.get(index).filter(|process| !process.is_empty()) else {
                continue;
            };

            let phase = visits.name(process, row[0]);
            let entry = rows.entry(((*process).to_owned(), phase)).or_default();
            for (name, metric) in [("CPU s", "cpu_s"), ("wakeups/s", "wakeups_s")] {
                if let Some(v) = value(name) {
                    entry.insert(metric, v);
                }
            }
        } else if column(&header, "wm CPU s").is_some() {
            let phase = visits.name("wm", row[0]);
            let entry = rows.entry(("wm".into(), phase)).or_default();
            for (name, metric) in [
                ("wall s", "wall_s"),
                ("wm CPU s", "cpu_s"),
                ("PSS MiB", "pss_mib"),
                ("p95", "lag_p95_ms"),
                ("probes", "lag_probes"),
                ("> 50 ms", "lag_slow"),
            ] {
                if let Some(v) = value(name) {
                    entry.insert(metric, v);
                }
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wm_and_peer_tables_are_read_by_header() {
        let text = "| phase | wall s | wm CPU s | PSS MiB | probes | lag p50 ms | p95 | max |\n|---|---:|---:|---:|---:|---:|---:|---:|\n| spawn | 6.18 | 3.03 (49.1% core) | 438.5 | 18 | 9.80 | 224.71 | 9 |\n| idle | 2.00 | 1.23 (61.5% core) | 570.6 | 0 | - | - | - |\n\n| phase | process | CPU s | % core | wakeups/s |\n|---|---|---:|---:|---:|\n| spawn | panel | 0.03 | 0.5 | 8.6 |\n";
        let rows = parse(&format!(
            "{text}\n| trial | sent |\n|---|---:|\n| cursor | 24 |\n"
        ));
        assert!(rows.keys().all(|(_, phase)| phase != "cursor"));
        assert_eq!(rows[&("wm".into(), "spawn".into())]["cpu_s"], 3.03);
        assert_eq!(rows[&("wm".into(), "spawn".into())]["lag_p95_ms"], 224.71);
        assert!(!rows[&("wm".into(), "idle".into())].contains_key("lag_p95_ms"));
        assert_eq!(rows[&("panel".into(), "spawn".into())]["wakeups_s"], 8.6);
    }
}
