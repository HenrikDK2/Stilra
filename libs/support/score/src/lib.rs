//! The performance score: areas, their weights and the gauge keys that feed each one. The single
//! source of truth for `stilra-profile` (report.md `Scores`, `scores.json`) and `stilra-bench`
//! (`batch.md` weighted verdict); `docs/development/stress-loop.md` quotes [`weights_line`].
//!
//! A gauge key is `family:path`. Families: `profiler` (profiler.json), `snapshot`
//! (memory.snapshot.json), `report` (report.json) and `batch` (a stress-batch metric key). A path
//! is dot-joined object keys; arrays add no segment and `*` matches one segment.

mod entry;
mod info;
mod paths;
mod table;

pub use entry::{Entry, Row, json, markdown, rank, totals};
pub use info::INFO;
pub use paths::{leaf_paths, unscored};
pub use table::{AREAS, Key};

/// Weight of the RAM area for stilra-wm while RSS exceeds [`WM_RAM_RSS_MIB`].
pub const WM_RAM_WEIGHT: u32 = 4;
pub const WM_RAM_RSS_MIB: f64 = 100.0;

/// The Stilra binary behind a process name. Nix `wrapProgram` renames `X` to `.X-wrapped`
/// (older wrappers `.X-wrap`), and Linux cuts a comm to 15 bytes, so `.stilra-wm-wrapped` also
/// reads `.stilra-wm-wrapp` or `.stilra-files-w`. Only dotted names lose the suffix.
pub fn binary(name: &str) -> &str {
    let Some(dotted) = name.strip_prefix('.') else {
        return name;
    };
    for (at, _) in dotted.match_indices("-w") {
        // `-w` through `-wrapped`: a cut or whole wrapper suffix; `-wrap` is the shortest whole.
        if at > 0 && "-wrapped".starts_with(&dotted[at..]) {
            return &dotted[..at];
        }
    }
    dotted
}

/// Whether a process or component name is stilra-wm (`wm`, `stilra-wm`, `.stilra-wm-wrap`).
pub fn is_wm(name: &str) -> bool {
    matches!(binary(name), "wm" | "stilra-wm")
}

/// One scored area.
pub struct Area {
    pub id: &'static str,
    /// The name `PERFORMANCE.md` uses.
    pub label: &'static str,
    pub weight: u32,
    /// Only an owner capture measures it (real GPU, input, transitions); cloud runs are simulated.
    pub owner: bool,
    pub keys: &'static [Key],
}

pub fn area(id: &str) -> Option<&'static Area> {
    AREAS.iter().find(|area| area.id == id)
}

/// The area and key definition of a gauge key, if one scores it.
pub fn classify(key: &str) -> Option<(&'static Area, &'static Key)> {
    AREAS
        .iter()
        .flat_map(|area| area.keys.iter().map(move |k| (area, k)))
        .find(|(_, k)| paths::matches(k.pattern, key))
}

/// Whether `key` is a count, setting or bookkeeping value that scores nothing on its own.
pub fn is_info(key: &str) -> bool {
    INFO.iter().any(|(pattern, _)| paths::matches(pattern, key))
}

/// The weight of `area` for one entry. `wm_rss_mib` is the stilra-wm RSS when the entry is a
/// stilra-wm one, else `None`.
pub fn weight(area: &Area, wm_rss_mib: Option<f64>) -> u32 {
    if area.id == "ram" && wm_rss_mib.is_some_and(|rss| rss > WM_RAM_RSS_MIB) {
        WM_RAM_WEIGHT
    } else {
        area.weight
    }
}

/// The weights as `PERFORMANCE.md` prints them; a test keeps the doc equal to this.
pub fn weights_line() -> String {
    let mut parts: Vec<String> = AREAS
        .iter()
        .map(|area| format!("{} ×{}", area.label, area.weight))
        .collect();
    parts.push(format!(
        "stilra-wm RAM ×{WM_RAM_WEIGHT} while RSS exceeds {WM_RAM_RSS_MIB:.0} MiB"
    ));
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_and_truncated_names_resolve_to_the_binary() {
        for (name, binary_name) in [
            (".stilra-wm-wrapped", "stilra-wm"),
            (".stilra-wm-wrap", "stilra-wm"),
            (".stilra-files-w", "stilra-files"),
            (".stilra-panel-wrapp", "stilra-panel"),
            (".firefox-wrappe", "firefox"),
            ("stilra-wm", "stilra-wm"),
            ("stilra-wallpape", "stilra-wallpape"),
            ("wm", "wm"),
        ] {
            assert_eq!(binary(name), binary_name, "{name}");
        }
        assert!(is_wm(".stilra-wm-wrap") && is_wm("wm") && is_wm("stilra-wm"));
        assert!(!is_wm(".stilra-files-w") && !is_wm("stilra-wm2"));
    }

    #[test]
    fn performance_doc_quotes_the_weights_of_the_table() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../docs/development/stress-loop.md"
        );
        let doc = std::fs::read_to_string(path).expect("stress-loop.md is readable");
        assert!(
            doc.contains(&weights_line()),
            "docs/development/stress-loop.md must contain: {}",
            weights_line()
        );
    }

    #[test]
    fn every_area_id_and_pattern_is_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for area in AREAS {
            assert!(seen.insert(area.id), "{}", area.id);
            for key in area.keys {
                assert!(seen.insert(key.pattern), "{}", key.pattern);
            }
        }
    }

    #[test]
    fn the_ram_weight_rises_only_for_a_large_wm() {
        let ram = area("ram").unwrap();
        assert_eq!(weight(ram, Some(100.0)), 1);
        assert_eq!(weight(ram, Some(100.5)), 4);
        assert_eq!(weight(ram, None), 1);
        assert_eq!(weight(area("cpu").unwrap(), Some(900.0)), 2);
    }
}
