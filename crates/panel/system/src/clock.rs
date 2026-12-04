use crate::calendar::{Date, date};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

/// A parsed time zone: UTC offset history plus a rule for later years.
#[derive(Debug)]
pub struct Clock {
    /// Sorted `(unix_seconds, utc_offset_seconds)` pairs.
    transitions: Vec<(i64, i32)>,
    /// Offset in effect before the first transition.
    initial: i32,
    /// POSIX rule used after the last transition.
    future: Option<crate::tz_rule::Rule>,
}

/// Wall-clock date and time in the configured zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub date: Date,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

const SECONDS_PER_MINUTE: i64 = 60;
const SECONDS_PER_HOUR: i64 = 3600;
const SECONDS_PER_DAY: i64 = 86400;

/// Size of the fixed TZif header: magic, version, reserved bytes, six counts.
const TZIF_HEADER_LEN: usize = 44;
const TZIF_COUNTS_START: usize = 20;
const TZIF_MAGIC: &[u8] = b"TZif";
const TZIF_VERSION_OFFSET: usize = 4;
const MAX_LOCAL_TIME_TYPES: usize = 256;

/// Bytes per local time type record: offset (4), dst flag (1), name index (1).
const LOCAL_TIME_TYPE_LEN: usize = 6;
const TRANSITION_TIME_LEN: usize = 8;

/// Section element counts from a TZif header, in file order.
struct TzifCounts {
    utc_indicators: usize,
    standard_indicators: usize,
    leap_seconds: usize,
    transitions: usize,
    local_time_types: usize,
    abbreviation_chars: usize,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid TZif zone")
}

fn read_counts(bytes: &[u8]) -> io::Result<TzifCounts> {
    let version = bytes.get(TZIF_VERSION_OFFSET);

    if bytes.get(..TZIF_MAGIC.len()) != Some(TZIF_MAGIC) || !matches!(version, Some(b'2' | b'3')) {
        return Err(invalid());
    }

    let count_bytes = bytes
        .get(TZIF_COUNTS_START..TZIF_HEADER_LEN)
        .ok_or_else(invalid)?;
    let mut counts = [0; 6];

    for (count, field) in counts.iter_mut().zip(count_bytes.as_chunks::<4>().0) {
        *count = u32::from_be_bytes(*field) as usize;
    }

    let [
        utc_indicators,
        standard_indicators,
        leap_seconds,
        transitions,
        local_time_types,
        abbreviation_chars,
    ] = counts;

    Ok(TzifCounts {
        utc_indicators,
        standard_indicators,
        leap_seconds,
        transitions,
        local_time_types,
        abbreviation_chars,
    })
}

/// Byte length of a data block whose transition times are `time_width` bytes.
fn block_size(counts: &TzifCounts, time_width: usize) -> io::Result<usize> {
    let fields = [
        (counts.utc_indicators, 1),
        (counts.standard_indicators, 1),
        (counts.leap_seconds, time_width + 4),
        (counts.transitions, time_width + 1),
        (counts.local_time_types, LOCAL_TIME_TYPE_LEN),
        (counts.abbreviation_chars, 1),
    ];

    fields
        .into_iter()
        .try_fold(0usize, |total, (count, width)| {
            total.checked_add(count.checked_mul(width)?)
        })
        .ok_or_else(invalid)
}

impl Clock {
    pub fn utc() -> Self {
        Self {
            transitions: Vec::new(),
            initial: 0,
            future: None,
        }
    }

    pub fn path() -> PathBuf {
        let Ok(zone) = env::var("TZ") else {
            return "/etc/localtime".into();
        };

        let zone = zone.trim_start_matches(':');
        let dir = env::var_os("TZDIR").unwrap_or_else(|| "/usr/share/zoneinfo".into());
        let zone_file = if zone.is_empty() { "UTC" } else { zone };

        Path::new(&dir).join(zone_file)
    }

    pub fn load() -> io::Result<Self> {
        Self::parse(&fs::read(Self::path())?)
    }

    /// Parse the 64-bit data block and POSIX footer of a TZif v2+ file.
    pub fn parse(bytes: &[u8]) -> io::Result<Self> {
        let first_block_len = block_size(&read_counts(bytes)?, 4)?;
        let second_header_start = TZIF_HEADER_LEN
            .checked_add(first_block_len)
            .ok_or_else(invalid)?;
        let second = bytes.get(second_header_start..).ok_or_else(invalid)?;

        let counts = read_counts(second)?;
        let length = block_size(&counts, 8)?;
        let block = second.get(TZIF_HEADER_LEN..).ok_or_else(invalid)?;
        let type_count = counts.local_time_types;
        let time_count = counts.transitions;

        if block.len() < length || !(1..=MAX_LOCAL_TIME_TYPES).contains(&type_count) {
            return Err(invalid());
        }

        let type_indices = &block[time_count * 8..time_count * 9];
        let type_records = &block[time_count * 9..];
        let offset_of_type = |type_index: usize| {
            let start = type_index * LOCAL_TIME_TYPE_LEN;
            let offset_bytes = type_records[start..start + 4].try_into().unwrap();

            i32::from_be_bytes(offset_bytes)
        };

        let mut transitions = Vec::with_capacity(time_count);
        let timestamps = block.as_chunks::<TRANSITION_TIME_LEN>().0.iter();

        for (timestamp, &type_index) in timestamps.zip(type_indices) {
            let time = i64::from_be_bytes(*timestamp);
            let out_of_order = transitions.last().is_some_and(|&(last, _)| last >= time);

            if usize::from(type_index) >= type_count || out_of_order {
                return Err(invalid());
            }

            transitions.push((time, offset_of_type(type_index.into())));
        }

        let footer = std::str::from_utf8(&block[length..])
            .map_err(|_| invalid())?
            .trim();

        Ok(Self {
            transitions,
            initial: offset_of_type(0),
            future: crate::tz_rule::Rule::parse(footer),
        })
    }

    pub fn local(&self, unix_seconds: i64) -> LocalTime {
        let index = self
            .transitions
            .partition_point(|&(time, _)| time <= unix_seconds);
        let mut offset = index
            .checked_sub(1)
            .map_or(self.initial, |last| self.transitions[last].1);
        if index == self.transitions.len()
            && let Some(rule) = &self.future
        {
            offset = rule.offset(unix_seconds);
        }

        let seconds = unix_seconds.saturating_add(i64::from(offset));

        LocalTime {
            date: date(seconds.div_euclid(SECONDS_PER_DAY)),
            hour: (seconds.rem_euclid(SECONDS_PER_DAY) / SECONDS_PER_HOUR) as u8,
            minute: (seconds.rem_euclid(SECONDS_PER_HOUR) / SECONDS_PER_MINUTE) as u8,
            second: seconds.rem_euclid(SECONDS_PER_MINUTE) as u8,
        }
    }

    /// Absolute Unix timestamp for the panel's realtime timerfd.
    pub fn next_minute(&self, unix_seconds: i64) -> i64 {
        let second = i64::from(self.local(unix_seconds).second);

        unix_seconds.saturating_add(SECONDS_PER_MINUTE - second)
    }
}
