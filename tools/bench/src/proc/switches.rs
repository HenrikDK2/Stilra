//! Procfs counts for threads seen at both edges of a sample.

use super::field;
use crate::common::Result;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub struct Switches(BTreeMap<(u32, u64), i64>);

impl Switches {
    pub fn read(pid: u32) -> Result<Self> {
        Self::at(Path::new("/proc").join(format!("{pid}/task")).as_path())
    }

    fn at(tasks: &Path) -> Result<Self> {
        let mut counters = BTreeMap::new();
        for entry in fs::read_dir(tasks).map_err(|error| format!("{}: {error}", tasks.display()))? {
            let entry = entry.map_err(|error| error.to_string())?;
            let dir = entry.path();
            let tid = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok())
                .ok_or_else(|| format!("{}: invalid thread ID", dir.display()))?;
            let read = |file: &str| {
                fs::read_to_string(dir.join(file))
                    .map_err(|error| format!("{}/{file}: {error}", dir.display()))
            };
            let before = started(&read("stat")?).ok_or("thread start tick missing")?;
            let status = read("status")?;
            let after = started(&read("stat")?).ok_or("thread start tick missing")?;
            if before != after {
                return Err(format!("thread {tid} changed while sampling"));
            }

            let count = field(&status, "voluntary_ctxt_switches")
                .filter(|count| *count >= 0)
                .ok_or_else(|| format!("thread {tid}: voluntary context switches unavailable"))?;
            counters.insert((tid, before), count);
        }

        if counters.is_empty() {
            return Err(format!("{}: no threads available", tasks.display()));
        }
        Ok(Self(counters))
    }

    /// Missing, newly observed, replaced and exited threads leave the interval unknown.
    pub fn since(&self, before: &Self) -> Option<i64> {
        if self.0.len() != before.0.len() {
            return None;
        }

        self.0.iter().try_fold(0i64, |total, (thread, end)| {
            let delta = end.checked_sub(*before.0.get(thread)?)?;
            (delta >= 0).then(|| total.checked_add(delta)).flatten()
        })
    }
}

fn started(stat: &str) -> Option<u64> {
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_io::Scratch;

    #[test]
    fn unavailable_thread_counters_and_turnover_remain_unknown() {
        let root = Scratch::new("thread-switches").unwrap();
        let thread = root.path().join("42");
        fs::create_dir(&thread).unwrap();
        let write = |start, status| {
            fs::write(
                thread.join("stat"),
                format!("42 (a) S {} {start}", "0 ".repeat(18).trim()),
            )
            .unwrap();
            fs::write(thread.join("status"), status).unwrap();
        };
        write(100, "voluntary_ctxt_switches: 0");
        let before = Switches::at(root.path()).unwrap();
        assert_eq!(before.since(&before), Some(0));

        write(100, "voluntary_ctxt_switches: 7");
        let after = Switches::at(root.path()).unwrap();
        assert_eq!(after.since(&before), Some(7));
        write(101, "voluntary_ctxt_switches: 9");
        assert_eq!(Switches::at(root.path()).unwrap().since(&before), None);
        write(101, "nonvoluntary_ctxt_switches: 99");
        assert!(Switches::at(root.path()).is_err());
    }
}
