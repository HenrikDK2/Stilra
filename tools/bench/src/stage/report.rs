//! Report assembly and atomic publishing (port of bench_report.py and bench_stats.py).

use super::build::Snapshot;
use crate::common::Result;
use crate::common::json::Json;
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

/// SHA-256 of `data` as lowercase hex.
pub fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut message = data.to_vec();
    message.push(0x80);

    while message.len() % 64 != 56 {
        message.push(0);
    }

    message.extend(((data.len() as u64) * 8).to_be_bytes());

    for block in message.chunks(64) {
        let mut w = [0u32; 64];

        for (i, word) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }

        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut v = h;

        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
        }

        for (state, add) in h.iter_mut().zip(v) {
            *state = state.wrapping_add(add);
        }
    }

    h.iter().map(|word| format!("{word:08x}")).collect()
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
