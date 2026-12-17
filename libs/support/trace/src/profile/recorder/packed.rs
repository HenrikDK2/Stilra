//! A lane record in 56 bytes instead of the 88 a [`Sample`] takes: the name is an index into a
//! table of the (few) distinct static names, the duration a sentinel, the thread and counter
//! flag share one word.
use super::Sample;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

const NO_DURATION: u64 = u64::MAX;
const COUNTER: u32 = 1 << 31;
const CACHE: usize = 64;

#[derive(Default)]
struct Names {
    ids: HashMap<(usize, usize), u32>,
    table: Vec<&'static str>,
}

static NAMES: Mutex<Option<Names>> = Mutex::new(None);

thread_local! {
    /// Last id seen per address bucket, so a push rarely takes the table lock.
    static RECENT: RefCell<[(usize, usize, u32); CACHE]> = const { RefCell::new([(0, 0, 0); CACHE]) };
}

fn intern(name: &'static str) -> u32 {
    let key = (name.as_ptr().addr(), name.len());
    let slot = (key.0 >> 3 ^ key.0 >> 9) % CACHE;
    let cached = RECENT.with(|recent| recent.borrow()[slot]);
    if (cached.0, cached.1) == key && key.1 != 0 {
        return cached.2;
    }

    let id = {
        let mut guard = NAMES.lock().unwrap();
        let names = guard.get_or_insert_default();
        let next = u32::try_from(names.table.len()).unwrap_or(0);
        let id = *names.ids.entry(key).or_insert(next);
        if id == next && names.table.len() == next as usize {
            names.table.push(name);
        }
        id
    };
    RECENT.with(|recent| recent.borrow_mut()[slot] = (key.0, key.1, id));
    id
}

/// The names interned so far, to resolve a whole run of records with one lock.
pub(in crate::profile::recorder) fn names() -> Vec<&'static str> {
    NAMES
        .lock()
        .unwrap()
        .as_ref()
        .map(|names| names.table.clone())
        .unwrap_or_default()
}

#[derive(Clone, Copy)]
pub(in crate::profile::recorder) struct Packed {
    timestamp_ns: u64,
    duration_ns: u64,
    args: [u64; 4],
    name: u32,
    /// Thread id; the top bit marks a counter.
    thread: u32,
}

impl Packed {
    pub(in crate::profile::recorder) fn new(sample: Sample) -> Self {
        let flag = if sample.counter { COUNTER } else { 0 };
        Self {
            timestamp_ns: sample.timestamp_ns,
            duration_ns: sample
                .duration_ns
                .map_or(NO_DURATION, |ns| ns.min(NO_DURATION - 1)),
            args: sample.args,
            name: intern(sample.name),
            thread: u32::try_from(sample.thread)
                .unwrap_or(COUNTER - 1)
                .min(COUNTER - 1)
                | flag,
        }
    }

    pub(in crate::profile::recorder) fn sample(&self, names: &[&'static str]) -> Sample {
        Sample {
            name: names.get(self.name as usize).copied().unwrap_or(""),
            timestamp_ns: self.timestamp_ns,
            duration_ns: (self.duration_ns != NO_DURATION).then_some(self.duration_ns),
            args: self.args,
            thread: (self.thread & !COUNTER) as usize,
            counter: self.thread & COUNTER != 0,
        }
    }

    pub(in crate::profile::recorder) fn timestamp_ns(&self) -> u64 {
        self.timestamp_ns
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_field_in_56_bytes() {
        assert_eq!(size_of::<Packed>(), 56);

        for (duration_ns, counter, name) in [
            (None, false, "frame"),
            (Some(7), true, "paint"),
            (Some(u64::MAX), false, "frame"),
        ] {
            let sample = Sample {
                name,
                timestamp_ns: 9,
                duration_ns,
                args: [1, 2, 3, 4],
                thread: 5,
                counter,
            };
            let back = Packed::new(sample).sample(&names());
            assert_eq!(
                (
                    back.name,
                    back.timestamp_ns,
                    back.args,
                    back.thread,
                    back.counter
                ),
                (name, 9, [1, 2, 3, 4], 5, counter)
            );
            assert_eq!(back.duration_ns, duration_ns.map(|ns| ns.min(u64::MAX - 1)));
        }
    }
}
