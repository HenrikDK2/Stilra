//! Failed shm GPU-import attempts, counted per (step, errno) with the buffer's size, format
//! and the Vulkan driver. Counting only: the import path decides nothing from this table.
use std::{
    collections::BTreeMap,
    io::{self, Write},
    sync::Mutex,
};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub step: &'static str,
    pub errno: u16,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    pub format: &'static str,
    pub driver: String,
}

static TABLE: Mutex<BTreeMap<Key, u64>> = Mutex::new(BTreeMap::new());

/// Distinct rows kept; further new keys are not counted.
const MAX_ROWS: usize = 512;

fn table() -> std::sync::MutexGuard<'static, BTreeMap<Key, u64>> {
    TABLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Clear failure counts when a new recording starts.
pub fn reset() {
    table().clear();
}

/// Counts one failure.
pub fn record(key: Key) {
    let mut table = table();
    if table.len() < MAX_ROWS || table.contains_key(&key) {
        *table.entry(key).or_insert(0) += 1;
    }
}

/// The counted rows, ordered by key.
pub fn rows() -> Vec<(Key, u64)> {
    table()
        .iter()
        .map(|(key, count)| (key.clone(), *count))
        .collect()
}

pub fn write(out: &mut impl Write, rows: &[(Key, u64)]) -> io::Result<()> {
    out.write_all(br#""shm_routes":["#)?;

    for (index, (key, count)) in rows.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        write!(
            out,
            r#"{{"step":"{}","errno":{},"count":{count},"width":{},"height":{},"bytes":{},"format":"{}","driver":"#,
            key.step, key.errno, key.width, key.height, key.bytes, key.format
        )?;
        stilra_trace::profile::json_string(out, &key.driver)?;
        out.write_all(b"}")?;
    }

    out.write_all(b"]")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn key(step: &'static str, errno: u16) -> Key {
        Key {
            step,
            errno,
            width: 800,
            height: 600,
            bytes: 1 << 21,
            format: "xrgb8888",
            driver: "radv".into(),
        }
    }

    #[test]
    fn failures_count_per_step_and_errno() {
        record(key("allocate", 12));
        record(key("allocate", 12));
        record(key("bind", 22));

        let rows = rows();
        let count = |step, errno| {
            rows.iter()
                .find(|(k, _)| k.step == step && k.errno == errno)
                .map(|(_, n)| *n)
        };

        assert_eq!(count("allocate", 12), Some(2));
        assert_eq!(count("bind", 22), Some(1));
        reset();
        assert!(super::rows().is_empty());
    }

    #[test]
    fn rows_name_size_format_and_driver() {
        let mut out = Vec::new();
        write(&mut out, &[(key("allocate", 12), 2)]).unwrap();

        assert_eq!(
            String::from_utf8(out).unwrap(),
            concat!(
                r#""shm_routes":[{"step":"allocate","errno":12,"count":2,"width":800,"#,
                r#""height":600,"bytes":2097152,"format":"xrgb8888","driver":"radv"}]"#
            )
        );
    }
}
