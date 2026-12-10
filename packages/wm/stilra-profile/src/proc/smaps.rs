//! Per-source totals of `/proc/PID/smaps` (memory.py `mapping`, `smaps_fields`, `mappings`).
// TODO dedupe: memory::mappings (memory.rs is ported by another group)

use crate::json::{Dict, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const FIELDS: [(&str, &str); 4] = [
    ("Size", "mapped_kib"),
    ("Rss", "rss_kib"),
    ("Pss", "pss_kib"),
    ("Swap", "swap_kib"),
];

/// `mapping(name)`: `(source, detail)` of one mapping's path name.
pub fn mapping(name: &str) -> (&'static str, String) {
    let deleted = || name.strip_suffix(" (deleted)").unwrap_or(name).to_owned();
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| name.starts_with(prefix));

    if name.starts_with("[stack") {
        ("Stacks", String::new())
    } else if starts(&["/dev/dri/", "/dev/kfd", "/dev/nvidia"]) {
        ("GPU driver mappings", deleted())
    } else if starts(&["/dmabuf", "dmabuf:", "/anon_inode:dmabuf", "/drm", "[drm"]) {
        ("DMA-BUF / DRM GEM", deleted())
    } else if starts(&[
        "/memfd:",
        "memfd:",
        "/dev/shm/",
        "/SYSV",
        "[anon_shmem:",
        "/tmp/wayland-shm",
        "/dev/zero (deleted)",
    ]) {
        ("SHM / memfd", deleted())
    } else if name.is_empty() || name == "[heap]" || name.starts_with("[anon:") {
        ("Heap / anonymous", String::new())
    } else if name.starts_with('[') {
        ("Kernel mappings", name.to_owned())
    } else {
        ("File-backed code / data", String::new())
    }
}

fn is_hex(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// `HEADER` = `^[0-9a-f]+-[0-9a-f]+ \S+ \S+ (\S+) (\d+)\s*(.*)$`: `(device, inode, name)`.
pub fn header(line: &str) -> Option<(&str, &str, &str)> {
    let (range, rest) = line.split_once(' ')?;
    let (start, end) = range.split_once('-')?;

    if !is_hex(start) || !is_hex(end) {
        return None;
    }

    let mut rest = rest;
    let mut words = [""; 3];

    for word in &mut words {
        let stop = rest.find(char::is_whitespace).unwrap_or(rest.len());
        *word = &rest[..stop];

        if word.is_empty() {
            return None;
        }

        rest = rest[stop..].strip_prefix(' ')?;
    }

    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();

    if digits == 0 {
        return None;
    }

    let name = rest[digits..].trim_start();
    let name = name.strip_suffix('\n').unwrap_or(name);

    // `.` stops at a newline, so a name holding one does not match.
    (!name.contains('\n')).then_some((words[2], &rest[..digits], name))
}

/// `mappings(path)`: rows sorted by `(source, detail)`, or `None` when unreadable.
pub fn mappings(path: &Path) -> Value {
    let Ok(bytes) = std::fs::read(path) else {
        return Value::Null;
    };

    let text = String::from_utf8_lossy(&bytes);
    let mut rows: BTreeMap<(&'static str, String), [i64; 4]> = BTreeMap::new();
    let mut pools: BTreeMap<(&'static str, String), BTreeSet<(String, String)>> = BTreeMap::new();
    let mut current: Option<(&'static str, String)> = None;

    for line in text.split_inclusive('\n') {
        if let Some((device, inode, name)) = header(line) {
            let (source, detail) = mapping(name);
            let key = (source, detail);
            rows.entry(key.clone()).or_insert([0; 4]);

            if source == "SHM / memfd" && inode != "0" {
                pools
                    .entry(key.clone())
                    .or_default()
                    .insert((device.to_owned(), inode.to_owned()));
            }

            current = Some(key);
            continue;
        }

        let (field, value) = line.split_once(':').unwrap_or((line, ""));

        if let (Some(index), Some(key)) =
            (FIELDS.iter().position(|(name, _)| *name == field), &current)
        {
            let amount = value
                .split_whitespace()
                .next()
                .and_then(|word| word.parse::<i64>().ok())
                .unwrap_or(0);
            rows.get_mut(key).expect("row exists")[index] += amount;
        }
    }

    let list: Vec<Value> = rows
        .into_iter()
        .map(|(key, values)| {
            let mut row = Dict::new();
            let pools = pools.get(&key).map_or(0, BTreeSet::len);
            row.insert("source", key.0);
            row.insert("detail", key.1);
            row.insert("pools", pools);

            for ((_, name), value) in FIELDS.iter().zip(values) {
                row.insert(*name, value);
            }

            Value::Dict(row)
        })
        .collect();

    Value::List(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_sources() {
        let line = concat!(
            "7f00-7f10 rw-s 00000000 00:01 4242                       ",
            "/memfd:wayland-shm (deleted)\n"
        );
        assert_eq!(
            header(line),
            Some(("00:01", "4242", "/memfd:wayland-shm (deleted)"))
        );
        assert_eq!(
            header("55d0-55d1 r--p 00000000 00:00 0 \n"),
            Some(("00:00", "0", ""))
        );
        assert_eq!(header("Rss:  4 kB\n"), None);
        assert_eq!(
            mapping("/memfd:wayland-shm (deleted)"),
            ("SHM / memfd", "/memfd:wayland-shm".into())
        );
        assert_eq!(mapping("[vdso]"), ("Kernel mappings", "[vdso]".into()));
    }
}
