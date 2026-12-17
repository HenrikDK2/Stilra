//! `opt_switches` counters of `profiler.json`: per switch, entries while it was on and off over a
//! batch, and the optional `opt_active` counts (entries that took the optimized path's work).

use crate::common::json::Json;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// One switch over all runs read so far.
#[derive(Default, Clone)]
pub struct Tally {
    pub file: String,
    /// Entries (hits plus startup entries) in runs where the switch was on / off.
    pub on: f64,
    pub off: f64,
    /// `opt_active` count, when the profiler writes one.
    pub active: Option<f64>,
}

pub type Tallies = BTreeMap<String, Tally>;

/// What a run's capture offered.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// No `profiler.json` in the capture.
    Missing,
    /// `profiler.json` without `opt_switches` sites.
    NoSwitches,
    Counted,
}

/// `opt_active` as name to count: an object of numbers, or an array of `{name, ...}` rows (the
/// count is the first of `active`, `count`, `hits`) or `[name, count]` pairs.
fn active(json: &Json) -> BTreeMap<String, f64> {
    let mut map = BTreeMap::new();
    if let Json::Obj(fields) = json {
        for (name, value) in fields {
            map.extend(value.as_f64().map(|n| (name.clone(), n)));
        }
    }
    for row in json.items() {
        let (name, count) = match row.items() {
            [n, c] => (n.as_str(), c.as_f64()),
            _ => (
                row.get("name").as_str(),
                ["active", "count", "hits"]
                    .iter()
                    .find_map(|k| row.get(k).as_f64()),
            ),
        };
        if let (Some(name), Some(count)) = (name, count) {
            *map.entry(name.to_owned()).or_insert(0.0) += count;
        }
    }
    map
}

/// Read one capture's counters.
pub fn read(capture: &Path) -> (Source, Tallies) {
    let Ok(text) = fs::read_to_string(capture.join("profiler.json")) else {
        return (Source::Missing, Tallies::new());
    };
    let Ok(json) = Json::parse(&text) else {
        return (Source::Missing, Tallies::new());
    };
    let sites = json.get("opt_switches").items();
    let mut map = Tallies::new();
    for site in sites {
        let name = site.get("name").as_str().unwrap_or("").to_owned();
        let tally = map.entry(name).or_default();
        tally.file = site.get("file").as_str().unwrap_or("").to_owned();
        // Startup entries (before profiling began) count: startup-only switches are exercised.
        let entries =
            site.get("hits").as_f64().unwrap_or(0.0) + site.get("startup").as_f64().unwrap_or(0.0);
        if site.get("on").as_bool() == Some(true) {
            tally.on += entries;
        } else {
            tally.off += entries;
        }
    }
    for (name, count) in active(json.get("opt_active")) {
        map.entry(name).or_default().active = Some(count);
    }
    let source = if sites.is_empty() {
        Source::NoSwitches
    } else {
        Source::Counted
    };
    (source, map)
}

/// Add `from` into `into`.
pub fn merge(into: &mut Tallies, from: Tallies) {
    for (name, t) in from {
        let entry = into.entry(name).or_default();
        if entry.file.is_empty() {
            entry.file = t.file;
        }
        entry.on += t.on;
        entry.off += t.off;
        entry.active = match (entry.active, t.active) {
            (Some(a), Some(b)) => Some(a + b),
            (a, b) => a.or(b),
        };
    }
}

fn count(n: f64) -> String {
    format!("{n:.0}")
}

/// The per-switch hit table: entries with the switch on and off, and `active` when recorded.
pub fn section(names: &[String], tallies: &Tallies) -> Vec<String> {
    let with_active = tallies.values().any(|t| t.active.is_some());
    let mut md = vec![
        "## Switch hits".into(),
        format!(
            "| switch | hits on | hits off |{} file |",
            if with_active { " active |" } else { "" }
        ),
        format!(
            "|---|---:|---:|{}---|",
            if with_active { "---:|" } else { "" }
        ),
    ];
    for name in names {
        let Some(t) = tallies.get(name) else {
            let blank = if with_active { " - |" } else { "" };
            md.push(format!("| {name} | 0 | 0 |{blank} not seen |"));
            continue;
        };
        let active = if with_active {
            format!(" {} |", t.active.map_or("-".into(), count))
        } else {
            String::new()
        };
        md.push(format!(
            "| {name} | {} | {} |{active} {} |",
            count(t.on),
            count(t.off),
            t.file
        ));
    }
    md.push(String::new());
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_split_by_state_and_active_is_read_in_either_shape() {
        let dir = std::env::temp_dir().join(format!("hits-split-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let text = r#"{"opt_switches":[{"name":"a","file":"x.rs","on":true,"hits":4,"startup":1},{"name":"b","file":"y.rs","on":false,"hits":7,"startup":0}],"opt_active":{"a":3}}"#;
        fs::write(dir.join("profiler.json"), text).unwrap();
        let (source, map) = read(&dir);
        assert_eq!(source, Source::Counted);
        assert_eq!(
            (map["a"].on, map["a"].off, map["a"].active),
            (5.0, 0.0, Some(3.0))
        );
        assert_eq!(
            (map["b"].on, map["b"].off, map["b"].active),
            (0.0, 7.0, None)
        );
        let rows = r#"{"opt_switches":[],"opt_active":[{"name":"a","count":2},["b",5]]}"#;
        fs::write(dir.join("profiler.json"), rows).unwrap();
        let (source, map) = read(&dir);
        assert_eq!(source, Source::NoSwitches);
        assert_eq!((map["a"].active, map["b"].active), (Some(2.0), Some(5.0)));
        fs::remove_file(dir.join("profiler.json")).unwrap();
        assert_eq!(read(&dir).0, Source::Missing);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_table_omits_active_when_never_recorded() {
        let mut t = Tallies::new();
        t.insert(
            "a".into(),
            Tally {
                file: "x.rs".into(),
                on: 3.0,
                ..Tally::default()
            },
        );
        let md = section(&["a".into(), "z".into()], &t).join("\n");
        assert!(!md.contains("active"), "{md}");
        assert!(md.contains("| a | 3 | 0 | x.rs |") && md.contains("| z | 0 | 0 | not seen |"));
    }
}
