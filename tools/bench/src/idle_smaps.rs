//! bench-idle memory split of one process from /proc/PID/smaps.

use crate::common::Result;
use std::collections::BTreeMap;
use std::fs;

/// Rss KiB per mapping, with the smaps head line's name and range.
pub fn smaps(pid: u32) -> Result<Vec<(String, String, i64)>> {
    let text = fs::read_to_string(format!("/proc/{pid}/smaps")).map_err(|e| e.to_string())?;
    let (mut rows, mut head) = (Vec::new(), None);

    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();

        if words.len() >= 5 && words[0].contains('-') && !words[0].contains(':') {
            let name = if words.len() > 5 {
                words[5..].join(" ")
            } else {
                "[anon]".to_owned()
            };
            head = Some((name, words[0].to_owned()));
        } else if words.first() == Some(&"Rss:")
            && let Some((name, range)) = head.clone()
        {
            rows.push((
                name,
                range,
                words.get(1).and_then(|v| v.parse().ok()).unwrap_or(0),
            ));
        }
    }

    Ok(rows)
}

/// PSS-style split: heap/anon, gpu-fd, shmem, driver-libs, other-libs, or the mapping's own name.
pub fn split(rows: &[(String, String, i64)]) -> BTreeMap<String, f64> {
    let mut totals: BTreeMap<String, f64> = BTreeMap::new();

    for (name, _, kib) in rows {
        let key = if name == "[heap]" || name == "[anon]" {
            "heap/anon"
        } else if ["dri", "nvidia", "amdgpu"].iter().any(|k| name.contains(k)) {
            "gpu-fd"
        } else if name.contains("memfd") || name.contains("shm") {
            "shmem"
        } else if name.starts_with('/')
            && ["vulkan", "mesa", "lvp", "llvm", "libLLVM"]
                .iter()
                .any(|k| name.contains(k))
        {
            "driver-libs"
        } else if name.starts_with('/') {
            "other-libs"
        } else {
            name
        };
        *totals.entry(key.to_owned()).or_default() += *kib as f64 / 1024.0;
    }

    totals
}
