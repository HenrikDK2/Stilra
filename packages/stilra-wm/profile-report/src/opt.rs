//! Per-switch counters of the `opt!` registry as a text table: gate hits (how often the switch
//! was evaluated) beside active counts (how often the new path ran), so a comparison can tell
//! "not exercised" from "exercised but never took the new path".

use std::fmt::Write;

/// One switch's counters, mirroring a `profiler.json` `opt_switches` row.
pub struct Row<'a> {
    pub name: &'a str,
    pub on: bool,
    pub hits: u64,
    pub startup: u64,
    pub active: u64,
    pub active_startup: u64,
}

/// A table with one line per switch: `name on hits active (startup hits/active)`.
pub fn table(process: &str, rows: &[Row<'_>]) -> String {
    let mut out =
        format!("opt switches ({process}): name state hits active startup-hits startup-active\n");
    for row in rows {
        let state = if row.on { "on" } else { "off" };
        let _ = writeln!(
            out,
            "{}\t{state}\t{}\t{}\t{}\t{}",
            row.name, row.hits, row.active, row.startup, row.active_startup
        );
    }
    out
}

/// The table for this process's live counters (no rows without `test-switches`).
#[allow(unused_assignments, unused_mut)]
pub fn live_table(process: &str) -> String {
    let mut text = table(process, &[]);
    stilra_sys::test_only!({
        let report = stilra_sys::opt::report();
        let rows: Vec<Row<'_>> = report
            .iter()
            .map(|r| Row {
                name: r.name,
                on: r.on,
                hits: r.hits,
                startup: r.startup,
                active: r.active,
                active_startup: r.active_startup,
            })
            .collect();
        text = table(process, &rows);
    });
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_lists_hits_and_active_per_switch() {
        let rows = [
            Row {
                name: "a",
                on: true,
                hits: 9,
                startup: 1,
                active: 4,
                active_startup: 0,
            },
            Row {
                name: "b",
                on: false,
                hits: 2,
                startup: 0,
                active: 0,
                active_startup: 0,
            },
        ];
        let text = table("wm", &rows);
        assert!(text.starts_with("opt switches (wm):"));
        assert!(text.contains("a\ton\t9\t4\t1\t0\n"));
        assert!(text.contains("b\toff\t2\t0\t0\t0\n"));
    }
}
