//! Names devices announce, cached by node ID, with per-device backoff so an
//! unnamed or silent device is not queried again every refresh.
use std::{collections::HashMap, time::Duration};

use super::{clock::Moment, names::Via};

/// First retry after this; doubles per failure up to [`MAX_BACKOFF`].
const FIRST_BACKOFF: Duration = Duration::from_secs(2);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
/// A found name is looked up again after this, and kept if that fails.
const TTL: Duration = Duration::from_secs(600);
const CAPACITY: usize = 512;

#[derive(Debug)]
enum Entry {
    Found { name: String, via: Via, at: Moment },
    Missed { failures: u32, retry: Moment },
}

#[derive(Debug, Default)]
pub struct Cache {
    entries: HashMap<u64, Entry>,
}

fn backoff(failures: u32) -> Duration {
    FIRST_BACKOFF
        .saturating_mul(
            1u32.checked_shl(failures.saturating_sub(1))
                .unwrap_or(u32::MAX),
        )
        .min(MAX_BACKOFF)
}

impl Cache {
    pub fn name(&self, node: u64) -> Option<(&str, Via)> {
        match self.entries.get(&node) {
            Some(Entry::Found { name, via, .. }) => Some((name, *via)),
            _ => None,
        }
    }

    /// Whether to query this device now: never asked, retry time reached, or
    /// the cached name has outlived its TTL.
    pub fn due(&self, node: u64, now: Moment) -> bool {
        match self.entries.get(&node) {
            None => true,
            Some(Entry::Missed { retry, .. }) => now >= *retry,
            Some(Entry::Found { at, .. }) => now.duration_since(*at) >= TTL,
        }
    }

    pub fn found(&mut self, node: u64, name: String, via: Via, now: Moment) {
        self.make_room(node);
        self.entries
            .insert(node, Entry::Found { name, via, at: now });
    }

    /// A failed lookup. A cached name stays and is retried after the first
    /// backoff; a device with no name backs off exponentially.
    pub fn missed(&mut self, node: u64, now: Moment) {
        self.make_room(node);
        let entry = match self.entries.remove(&node) {
            Some(Entry::Found { name, via, .. }) => Entry::Found {
                name,
                via,
                at: now.checked_sub(TTL - FIRST_BACKOFF).unwrap_or(now),
            },
            Some(Entry::Missed { failures, .. }) => Entry::Missed {
                failures: failures.saturating_add(1),
                retry: now + backoff(failures.saturating_add(1)),
            },
            None => Entry::Missed {
                failures: 1,
                retry: now + backoff(1),
            },
        };
        self.entries.insert(node, entry);
    }

    /// Bound memory: when full, drop the entry that retries soonest, never a
    /// found name unless nothing else exists.
    fn make_room(&mut self, node: u64) {
        if self.entries.len() < CAPACITY || self.entries.contains_key(&node) {
            return;
        }
        let victim = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| match entry {
                Entry::Missed { retry, .. } => (0, Some(*retry)),
                Entry::Found { at, .. } => (1, Some(*at)),
            })
            .map(|(node, _)| *node);
        if let Some(victim) = victim {
            self.entries.remove(&victim);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    const NODE: u64 = 7;

    #[test]
    fn a_silent_device_backs_off_exponentially_to_the_ceiling() {
        let mut cache = Cache::default();
        let start = Moment::now();
        let mut now = start;
        assert!(cache.due(NODE, now));
        let mut waits = vec![];
        for _ in 0..12 {
            cache.missed(NODE, now);
            assert!(!cache.due(NODE, now));
            let wait = (1..=400u64)
                .map(Duration::from_secs)
                .find(|wait| cache.due(NODE, now + *wait))
                .unwrap();
            waits.push(wait.as_secs());
            now += wait;
        }
        assert_eq!(waits, [2, 4, 8, 16, 32, 64, 128, 256, 300, 300, 300, 300]);
    }

    #[test]
    fn refreshing_every_two_seconds_does_not_query_a_backed_off_device() {
        let mut cache = Cache::default();
        let start = Moment::now();
        let mut queries = 0;
        for tick in 0..150u64 {
            let now = start + Duration::from_secs(tick * 2);
            if cache.due(NODE, now) {
                queries += 1;
                cache.missed(NODE, now);
            }
        }
        // 5 minutes of 2 s ticks: 2, 4, 8, 16, 32, 64, 128 s gaps, not 150 queries.
        assert!(queries <= 9, "{queries}");
    }

    #[test]
    fn a_found_name_is_served_until_its_ttl_and_survives_a_failed_refresh() {
        let mut cache = Cache::default();
        let start = Moment::now();
        cache.found(NODE, "pc-3".into(), Via::NetBios, start);
        assert_eq!(cache.name(NODE), Some(("pc-3", Via::NetBios)));
        assert!(!cache.due(NODE, start + Duration::from_secs(599)));
        assert!(cache.due(NODE, start + TTL));
        cache.missed(NODE, start + TTL);
        assert_eq!(cache.name(NODE), Some(("pc-3", Via::NetBios)), "kept");
        assert!(!cache.due(NODE, start + TTL));
        assert!(cache.due(NODE, start + TTL + FIRST_BACKOFF));
    }

    #[test]
    fn a_new_name_replaces_the_old_and_unrelated_devices_are_independent() {
        let mut cache = Cache::default();
        let now = Moment::now();
        cache.found(NODE, "old".into(), Via::Llmnr, now);
        cache.found(NODE, "new".into(), Via::Mdns, now);
        assert_eq!(cache.name(NODE), Some(("new", Via::Mdns)));
        cache.missed(8, now);
        assert!(cache.due(NODE + 2, now));
        assert_eq!(cache.name(8), None);
    }

    #[test]
    fn the_cache_is_bounded_and_prefers_dropping_failures_over_names() {
        let mut cache = Cache::default();
        let now = Moment::now();
        cache.found(1, "keep".into(), Via::Llmnr, now);
        for node in 2..(CAPACITY as u64 + 50) {
            cache.missed(node, now);
        }
        assert!(cache.entries.len() <= CAPACITY);
        assert_eq!(cache.name(1), Some(("keep", Via::Llmnr)));
    }

    #[test]
    fn backoff_never_overflows() {
        assert_eq!(backoff(0), FIRST_BACKOFF);
        assert_eq!(backoff(u32::MAX), MAX_BACKOFF);
        assert_eq!(backoff(40), MAX_BACKOFF);
    }
}
