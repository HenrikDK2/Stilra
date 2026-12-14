//! Window evidence from one profiled idle run: the wm's own `dump` (trace spans, frame log,
//! memory snapshot), requested over its profile socket. Only spans inside the measured window
//! count; trace stamps are CLOCK_MONOTONIC like `idle_probe::monotonic_s`.

use crate::common::Result;
use crate::common::json::Json;
use regex_lite::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

mod control;
pub use control::request;

#[derive(Default, Clone)]
pub struct Profile {
    pub metrics: BTreeMap<String, f64>,
    pub sources: Vec<(String, f64)>,
    pub misses: Vec<(String, u64)>,
    pub report_error: Option<String>,
}

impl Profile {
    pub fn get(&self, key: &str) -> f64 {
        self.metrics.get(key).copied().unwrap_or(0.0)
    }
}

/// Prepare the profiling directory and variables for a measured idle session.
/// Existing captures are retained; workloads choose whether to clear them first.
pub fn environment(directory: &Path) -> Result<[(&'static str, String); 2]> {
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let full = fs::canonicalize(directory).map_err(|error| error.to_string())?;

    Ok([
        ("WM_PROFILE", full.display().to_string()),
        ("STILRA_PROFILE", "1".into()),
    ])
}

/// Ask the compositor to dump its rings and snapshots into `directory`.
pub fn dump(runtime: &Path, display: &str, directory: &Path) -> Result<()> {
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    request(runtime, display, &format!("dump {}", directory.display())).map(drop)
}

/// Wake source name of a main-loop token, as the profile report names it.
pub fn token_name(token: u64) -> String {
    const WM: u64 = 1 << 55;
    const GPU: u64 = 1 << 60;
    let fixed: [(u64, &str); 39] = [
        (1, "client accept"),
        (2, "wayland clients"),
        (3, "signals"),
        (5, "headless tick"),
        (6, "drm flip events"),
        (7, "repaint timer"),
        (8, "config saved"),
        (9, "termination signal"),
        (10, "overlay timer"),
        (11, "autostart"),
        (12, "capture fence"),
        (13, "portal spawn"),
        (14, "night light timer"),
        (15, "commit timing"),
        (16, "effects prewarm"),
        (17, "map timeout"),
        (18, "config reload"),
        (19, "capture idle pages"),
        (20, "shm pool release"),
        (WM, "input hotplug"),
        (WM + 1, "fake KMS nodes"),
        (WM + 3, "KMS devices (logind)"),
        (WM + 4, "fake vblank"),
        (1 << 57, "logind suspend"),
        ((1 << 57) + 1, "system bell"),
        ((1 << 57) + 2, "profile control"),
        ((1 << 57) + 3, "profile bisect timer"),
        ((1 << 57) + 16, "workspace indicator"),
        ((1 << 57) + 17, "control socket"),
        (1 << 58, "screensaver bus"),
        (1 << 59, "idle timer"),
        (GPU, "gpu complete"),
        (GPU + 1, "gpu retry timer"),
        (GPU + 2, "gpu frame fence"),
        (GPU + 3, "gpu staging idle"),
        (1 << 62, "xwayland listener"),
        ((1 << 62) + 1, "xwayland ready"),
        ((1 << 62) + 2, "xwayland wire"),
        (u64::MAX - 1, "dma-buf fence"),
    ];

    if let Some((_, name)) = fixed.iter().find(|(value, _)| *value == token) {
        return (*name).to_owned();
    }

    let families: [(u64, u64, &str); 4] = [
        (1 << 54, 1 << 55, "evdev input device slot"),
        (1 << 56, (1 << 56) + 16, "fake input device"),
        (1 << 61, 1 << 62, "security-context listener"),
        (1 << 63, u64::MAX - 1, "xwayland selection transfer"),
    ];

    families
        .iter()
        .find(|(first, end, _)| (*first..*end).contains(&token))
        .map_or_else(
            || format!("unmapped wm token {token}"),
            |(first, _, name)| format!("{name} {}", token - first),
        )
}

/// Nearest-rank percentile, 0.0 when empty.
pub fn percentile(values: &[f64], rank: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }

    let mut ordered = values.to_vec();
    ordered.sort_by(f64::total_cmp);
    let at = (rank / 100.0 * ordered.len() as f64).round_ties_even() as i64 - 1;

    ordered[at.clamp(0, ordered.len() as i64 - 1) as usize]
}

pub struct Event {
    pub ts: f64,
    pub name: String,
    pub ph: String,
    pub tid: i64,
    pub dur: f64,
    pub arg0: u64,
    pub arg1: f64,
}

pub fn events(directory: &Path) -> Result<Vec<Event>> {
    let text = fs::read_to_string(directory.join("wm.trace.json"))
        .map_err(|e| format!("wm.trace.json: {e}"))?;
    // Tokens reach 2^64: keep them exact by quoting long integers before the f64 parser.
    let long = Regex::new(r#"("arg0"\s*:\s*)(\d{16,})"#).map_err(|e| e.to_string())?;
    let json = Json::parse(&long.replace_all(&text, r#"${1}"${2}""#))?;
    let number = |value: &Json| {
        value
            .as_f64()
            .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
            .unwrap_or(0.0)
    };

    Ok(json
        .get("traceEvents")
        .items()
        .iter()
        .filter(|e| e.get("ts").as_f64().is_some())
        .map(|e| Event {
            ts: number(e.get("ts")),
            name: e.get("name").as_str().unwrap_or("").to_owned(),
            ph: e.get("ph").as_str().unwrap_or("").to_owned(),
            tid: number(e.get("tid")) as i64,
            dur: number(e.get("dur")),
            arg0: e.get("args").get("arg0").as_str().map_or_else(
                || number(e.get("args").get("arg0")) as u64,
                |s| s.parse().unwrap_or(0),
            ),
            arg1: number(e.get("args").get("arg1")),
        })
        .collect())
}

pub fn frames(directory: &Path) -> Vec<Json> {
    fs::read_to_string(directory.join("frames.jsonl"))
        .map(|text| {
            text.lines()
                .filter_map(|line| Json::parse(line).ok())
                .collect()
        })
        .unwrap_or_default()
}

pub fn truthy(value: &Json) -> bool {
    match value {
        Json::Bool(flag) => *flag,
        Json::Num(number) => *number != 0.0,
        Json::Str(text) => !text.is_empty(),
        _ => false,
    }
}

/// PSS MiB of labelled regions and tracked pixel gauges at the dump, from the memory snapshot.
pub fn regions(directory: &Path) -> Result<BTreeMap<String, f64>> {
    let text = fs::read_to_string(directory.join("memory.snapshot.json"))
        .map_err(|e| format!("memory.snapshot.json: {e}"))?;
    let snapshot = Json::parse(&text)?;
    let class = |name: &str| {
        snapshot
            .get("kernel")
            .get("classes")
            .items()
            .iter()
            .find(|row| row.get("class").as_str() == Some(name))
            .and_then(|row| row.get("pss_kib").as_f64())
            .map_or(0.0, |kib| kib / 1024.0)
    };

    let gauge = |name: &str| {
        snapshot
            .get("categories")
            .items()
            .iter()
            .filter(|row| {
                row.get("name")
                    .as_str()
                    .map(|n| n.trim_start_matches("memory:"))
                    == Some(name)
            })
            .map(|row| row.get("bytes").as_f64().unwrap_or(0.0) / 1048576.0)
            .fold(0.0, |a, b| a + b)
    };

    Ok(BTreeMap::from([
        ("pixels".to_owned(), class("named:pixels")),
        ("vk_host_import".to_owned(), class("named:vk-host-import")),
        ("pixel_copies".to_owned(), gauge("Surface pixel copy")),
        ("software_canvas".to_owned(), gauge("Software canvas")),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_keeps_existing_capture_and_uses_a_canonical_directory() {
        let scratch = crate::fixture_io::Scratch::new("idle-profile-env-").unwrap();
        let directory = scratch.path().join("capture");
        let configured = environment(&directory).unwrap();
        let expected = [
            (
                "WM_PROFILE",
                directory.canonicalize().unwrap().display().to_string(),
            ),
            ("STILRA_PROFILE", "1".to_owned()),
        ];
        assert_eq!(configured, expected);
        let retained = directory.join("capture.json");
        fs::write(&retained, "retained").unwrap();
        assert_eq!(environment(&directory.join(".")).unwrap(), expected);
        assert_eq!(fs::read_to_string(&retained).unwrap(), "retained");
        let error = fs::create_dir_all(&retained).unwrap_err().to_string();
        assert_eq!(environment(&retained).unwrap_err(), error);
    }

    #[test]
    fn percentile_is_nearest_rank_with_even_rounding() {
        assert_eq!(percentile(&[], 50.0), 0.0);
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0, 5.0], 50.0), 2.0);
        assert_eq!(percentile(&[5.0, 1.0, 3.0], 99.0), 5.0);
    }

    #[test]
    fn tokens_name_fixed_and_family_wake_sources() {
        assert_eq!(token_name(1 << 60), "gpu complete");
        assert_eq!(token_name((1 << 54) + 3), "evdev input device slot 3");
        assert_eq!(token_name(4), "unmapped wm token 4");
    }
}
