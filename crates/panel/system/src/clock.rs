use crate::calendar::{Date, date};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Clock {
    transitions: Vec<(i64, i32)>,
    initial: i32,
    future: Option<crate::tz_rule::Rule>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub date: Date,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid TZif zone")
}

fn header(bytes: &[u8]) -> io::Result<[usize; 6]> {
    if bytes.get(..4) != Some(b"TZif") || !matches!(bytes.get(4), Some(b'2' | b'3')) {
        return Err(invalid());
    }
    let mut counts = [0; 6];
    for (count, field) in counts
        .iter_mut()
        .zip(bytes.get(20..44).ok_or_else(invalid)?.chunks_exact(4))
    {
        *count = u32::from_be_bytes(field.try_into().unwrap()) as usize;
    }
    Ok(counts)
}

fn size([gmt, std, leap, time, types, chars]: [usize; 6], width: usize) -> io::Result<usize> {
    let fields = [
        (gmt, 1),
        (std, 1),
        (leap, width + 4),
        (time, width + 1),
        (types, 6),
        (chars, 1),
    ];
    fields
        .into_iter()
        .try_fold(0usize, |total, (n, w)| total.checked_add(n.checked_mul(w)?))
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
        Path::new(&dir).join(if zone.is_empty() { "UTC" } else { zone })
    }

    pub fn load() -> io::Result<Self> {
        Self::parse(&fs::read(Self::path())?)
    }

    pub fn parse(bytes: &[u8]) -> io::Result<Self> {
        let second = bytes
            .get(
                44usize
                    .checked_add(size(header(bytes)?, 4)?)
                    .ok_or_else(invalid)?..,
            )
            .ok_or_else(invalid)?;
        let counts = header(second)?;
        let [_, _, _, times, types, _] = counts;
        let length = size(counts, 8)?;
        let block = second.get(44..).ok_or_else(invalid)?;
        if block.len() < length || !(1..=256).contains(&types) {
            return Err(invalid());
        }
        let indices = &block[times * 8..times * 9];
        let offsets = &block[times * 9..];
        let offset = |index: usize| {
            i32::from_be_bytes(offsets[index * 6..index * 6 + 4].try_into().unwrap())
        };
        let mut transitions = Vec::with_capacity(times);
        for (timestamp, &index) in block.chunks_exact(8).zip(indices) {
            let time = i64::from_be_bytes(timestamp.try_into().unwrap());
            if usize::from(index) >= types
                || transitions.last().is_some_and(|&(last, _)| last >= time)
            {
                return Err(invalid());
            }
            transitions.push((time, offset(index.into())));
        }
        let footer = std::str::from_utf8(&block[length..])
            .map_err(|_| invalid())?
            .trim();
        Ok(Self {
            transitions,
            initial: offset(0),
            future: crate::tz_rule::Rule::parse(footer),
        })
    }

    pub fn local(&self, unix_seconds: i64) -> LocalTime {
        let index = self
            .transitions
            .partition_point(|&(time, _)| time <= unix_seconds);
        let mut offset = index
            .checked_sub(1)
            .map_or(self.initial, |i| self.transitions[i].1);
        if index == self.transitions.len()
            && let Some(rule) = &self.future
        {
            offset = rule.offset(unix_seconds);
        }
        let seconds = unix_seconds.saturating_add(i64::from(offset));
        LocalTime {
            date: date(seconds.div_euclid(86400)),
            hour: (seconds.rem_euclid(86400) / 3600) as u8,
            minute: (seconds.rem_euclid(3600) / 60) as u8,
            second: seconds.rem_euclid(60) as u8,
        }
    }

    /// Absolute Unix timestamp for the panel's realtime timerfd.
    pub fn next_minute(&self, unix_seconds: i64) -> i64 {
        unix_seconds.saturating_add(60 - i64::from(self.local(unix_seconds).second))
    }
}
