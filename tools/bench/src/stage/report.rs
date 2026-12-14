//! Report assembly and atomic publishing (port of bench_report.py and bench_stats.py).

use super::build::Snapshot;
use crate::common::Result;
use crate::common::json::Json;
pub use crate::common::sha256::sha256;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Nearest-rank summary of samples; null fields when empty.
pub fn stats(values: &[f64]) -> Json {
    let mut ordered = values.to_vec();
    ordered.sort_by(f64::total_cmp);
    let rank = |percentile: usize| {
        if ordered.is_empty() {
            Json::Null
        } else {
            Json::Num(ordered[(ordered.len() * percentile).div_ceil(100) - 1])
        }
    };

    let edge = |last: bool| match (last, ordered.first(), ordered.last()) {
        (false, Some(v), _) | (true, _, Some(v)) => Json::Num(*v),
        _ => Json::Null,
    };

    Json::Obj(vec![
        ("n".into(), Json::Num(ordered.len() as f64)),
        ("min".into(), edge(false)),
        ("p50".into(), rank(50)),
        ("p95".into(), rank(95)),
        ("p99".into(), rank(99)),
        ("max".into(), edge(true)),
    ])
}

pub fn obj(fields: Vec<(&str, Json)>) -> Json {
    Json::Obj(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

pub fn text(value: &str) -> Json {
    Json::Str(value.to_owned())
}

pub fn file_sha256(path: &Path) -> Result<String> {
    Ok(sha256(
        &fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?,
    ))
}

pub fn hostname_hash() -> String {
    let name = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();

    sha256(name.trim().as_bytes())[..8].to_owned()
}

/// (year, month, day) of a day count since 1970-01-01.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };

    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// `recorded_at` in the form Python's `isoformat()` printed for UTC.
pub fn now_iso() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let rest = secs.rem_euclid(86_400);

    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:06}+00:00",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        now.subsec_micros()
    )
}

pub fn affinity() -> Vec<Json> {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let list = status
        .lines()
        .find_map(|l| l.strip_prefix("Cpus_allowed_list:"))
        .unwrap_or("");

    crate::slot::parse_cpu_list(list.trim())
        .into_iter()
        .map(|c| Json::Num(c as f64))
        .collect()
}

pub fn make_stage2_report(
    snapshot: &Snapshot,
    renderers: &[&str],
    count: usize,
    repeats: usize,
    rows: Vec<Json>,
    expanded: bool,
) -> Result<Json> {
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let machine = obj(vec![
        ("host", text(&hostname_hash())),
        ("kernel", text(kernel.trim())),
        ("cpus", Json::Arr(affinity())),
    ]);
    let size = fs::metadata(snapshot.directory.join("wm"))
        .map_err(|e| e.to_string())?
        .len();
    let hashes = snapshot.binary_hashes()?;

    Ok(obj(vec![
        ("schema", Json::Num(2.0)),
        ("expanded", Json::Bool(expanded)),
        ("revision", text(&snapshot.revision())),
        ("machine", machine),
        ("recorded_at", text(&now_iso())),
        ("samples", Json::Num(count as f64)),
        ("repeats", Json::Num(repeats as f64)),
        (
            "renderers",
            Json::Arr(renderers.iter().map(|r| text(r)).collect()),
        ),
        ("rows", Json::Arr(rows)),
        ("binary_bytes", Json::Num(size as f64)),
        (
            "binaries_sha256",
            Json::Obj(hashes.into_iter().map(|(k, v)| (k, Json::Str(v))).collect()),
        ),
    ]))
}

/// JSON indented by two spaces, like Python's `json.dump(indent=2)`.
pub fn pretty(value: &Json) -> String {
    let mut out = String::new();
    emit(value, 0, &mut out);

    out
}

fn emit(value: &Json, depth: usize, out: &mut String) {
    let pad = |n: usize| "  ".repeat(n);

    match value {
        Json::Arr(items) if !items.is_empty() => {
            out.push_str("[\n");

            for (i, item) in items.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                emit(item, depth + 1, out);
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }

            out.push_str(&pad(depth));
            out.push(']');
        }
        Json::Obj(fields) if !fields.is_empty() => {
            out.push_str("{\n");

            for (i, (key, item)) in fields.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                out.push_str(&Json::Str(key.clone()).write());
                out.push_str(": ");
                emit(item, depth + 1, out);
                out.push_str(if i + 1 < fields.len() { ",\n" } else { "\n" });
            }

            out.push_str(&pad(depth));
            out.push('}');
        }
        other => out.push_str(&other.write()),
    }
}

/// Write the report through a temporary file in the destination directory.
pub fn write_report(destination: &Path, result: &Json) -> Result<()> {
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let scratch = parent.join(format!(
        ".{}.{}.tmp",
        std::process::id(),
        destination
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned())
    ));
    fs::write(&scratch, pretty(result) + "\n").map_err(|e| e.to_string())?;
    fs::rename(&scratch, destination).map_err(|e| e.to_string())?;
    eprintln!("{}", destination.display());

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn stats_use_nearest_rank() {
        let summary = stats(&[5.0, 1.0, 3.0]);
        assert_eq!(summary.get("p50").as_f64(), Some(3.0));
        assert_eq!(summary.get("n").as_f64(), Some(3.0));
        assert_eq!(stats(&[]).get("p50"), &Json::Null);
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_797), (2026, 12, 10));
    }

    #[test]
    fn pretty_matches_python_indent() {
        let value = obj(vec![
            ("a", Json::Arr(vec![Json::Num(1.0), Json::Num(2.0)])),
            ("b", Json::Arr(vec![])),
        ]);
        assert_eq!(
            pretty(&value),
            "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": []\n}"
        );
    }
}
