//! One segment file to records, and a record to its Chrome trace event.
//!
//! Format: libs/support/trace/src/profile/recorder/session/segment.rs. A segment is a zstd frame
//! (raw when libzstd was missing) holding `SPS1`, the name table, then fixed 57-byte records.

use crate::json::Value;
use crate::obj;

const MAGIC: &[u8] = b"SPS1";
const ZSTD_MAGIC: &[u8] = b"\x28\xb5\x2f\xfd";
pub const NO_DURATION: u64 = u64::MAX;
/// `struct.Struct("<IQQQQQQIB")`.
const RECORD_SIZE: usize = 57;

/// One sample record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: u32,
    pub stamp: u64,
    pub duration: u64,
    pub args: [u64; 4],
    pub thread: u32,
    pub counter: u8,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().expect("8 bytes"))
}

fn record(bytes: &[u8]) -> Record {
    Record {
        name: u32::from_le_bytes(bytes[0..4].try_into().expect("4 bytes")),
        stamp: u64_at(bytes, 4),
        duration: u64_at(bytes, 12),
        args: [
            u64_at(bytes, 20),
            u64_at(bytes, 28),
            u64_at(bytes, 36),
            u64_at(bytes, 44),
        ],
        thread: u32::from_le_bytes(bytes[52..56].try_into().expect("4 bytes")),
        counter: bytes[56],
    }
}

/// Maximum distinct event names accepted in a single segment.
const MAX_NAMES: usize = 65_536;

/// `(names, records)` of one segment file, or `None` when truncated, foreign or undecodable.
pub fn decode(data: &[u8]) -> Option<(Vec<String>, Vec<Record>)> {
    let unpacked;

    let data = if data.starts_with(ZSTD_MAGIC) {
        unpacked = stilra_sys_net::zstd::decompress(data)?;
        &unpacked[..]
    } else {
        data
    };

    if data.len() < 12 || &data[..4] != MAGIC {
        return None;
    }

    let count = usize::try_from(u32_at(data, 4)?).ok()?;
    let mut offset = 8;

    // Each name entry consumes at least a 2-byte length prefix.
    if count > MAX_NAMES || count > (data.len().saturating_sub(offset)) / 2 {
        return None;
    }

    let mut names = Vec::with_capacity(count);

    for _ in 0..count {
        let length = usize::from(u16_at(data, offset)?);
        offset += 2;
        names.push(String::from_utf8_lossy(data.get(offset..offset + length)?).into_owned());
        offset += length;
    }

    let total = usize::try_from(u32_at(data, offset)?).ok()?;
    offset += 4;
    let expected = total.checked_mul(RECORD_SIZE)?;
    let end = offset.checked_add(expected)?;
    let body = data.get(offset..end)?;

    Some((
        names,
        body.as_chunks::<RECORD_SIZE>()
            .0
            .iter()
            .map(|chunk| record(chunk))
            .collect(),
    ))
}

pub fn name_of<'a>(names: &'a [String], record: &Record) -> &'a str {
    names.get(record.name as usize).map_or("?", String::as_str)
}

/// The Chrome trace event `Snapshot::write_chrome` would have written for one record.
pub fn event(name: &str, record: &Record, pid: i64) -> Value {
    let mut result = obj! {
        "pid" => pid,
        "tid" => record.thread,
        "ts" => record.stamp as f64 / 1000.0,
        "name" => name,
    };

    let [a0, a1, a2, a3] = record.args;

    if record.duration != NO_DURATION {
        result.set("ph", "X");
        result.set("dur", record.duration as f64 / 1000.0);
    } else if record.counter != 0 {
        result.set("ph", "C");
    } else {
        result.set("ph", "i");
        result.set("s", "t");
    }

    let args = if record.counter != 0 && name.starts_with("memory:") {
        obj! { "value" => a0, "id" => a1, "width" => a2, "height" => a3 }
    } else if record.counter != 0 {
        obj! { "value" => a0 }
    } else {
        obj! { "arg0" => a0, "arg1" => a1, "arg2" => a2, "arg3" => a3 }
    };
    result.set("args", args);

    result
}

#[cfg(any(test, feature = "test-support"))]
pub fn encode(names: &[&str], records: &[Record]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend((names.len() as u32).to_le_bytes());

    for name in names {
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(name.as_bytes());
    }

    out.extend((records.len() as u32).to_le_bytes());

    for item in records {
        out.extend(item.name.to_le_bytes());
        out.extend(item.stamp.to_le_bytes());
        out.extend(item.duration.to_le_bytes());

        for arg in item.args {
            out.extend(arg.to_le_bytes());
        }

        out.extend(item.thread.to_le_bytes());
        out.push(item.counter);
    }

    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn truncated_record_body_and_excessive_name_count_return_none() {
        let rec = Record {
            name: 0,
            stamp: 100,
            duration: 50,
            args: [0; 4],
            thread: 1,
            counter: 0,
        };
        let encoded = encode(&["tick"], &[rec, rec]);
        assert_eq!(decode(&encoded).unwrap().1.len(), 2);

        // Truncated right on a RECORD_SIZE boundary (1 of 2 records present) must fail.
        let truncated = &encoded[..encoded.len() - RECORD_SIZE];
        assert!(decode(truncated).is_none());

        // Huge name count claiming more names than bytes available must fail immediately.
        let mut huge_names = MAGIC.to_vec();
        huge_names.extend(u32::MAX.to_le_bytes());
        huge_names.extend(0u32.to_le_bytes());
        assert!(decode(&huge_names).is_none());
    }
}
