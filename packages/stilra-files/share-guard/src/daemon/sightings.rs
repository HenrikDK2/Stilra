//! A trusted network saved without a fingerprint is recorded only after the
//! same fingerprint and router proof were seen on two separate connections
//! at least [`limits::SIGHTING_GAP_SECS`] apart, so an impostor network seen
//! first after an upgrade is not pinned. Sightings live in memory only.
use std::collections::BTreeMap;
use stilra_samba_admin::fingerprint::{Anchor, Fingerprint};

use stilra_share_guard::limits;

struct Sighting {
    seen: Fingerprint,
    anchor: Anchor,
    at: u64,
    connection: String,
}

#[derive(Default)]
pub struct Sightings(BTreeMap<(u32, String), Sighting>);

impl Sightings {
    /// Whether this sighting completes the pair and may be recorded. A first
    /// one is remembered; one that differs replaces the earlier and records
    /// nothing, with no notice.
    pub fn confirm(
        &mut self,
        at: u64,
        who: (u32, &str),
        (seen, anchor): (&Fingerprint, &Anchor),
        connection: &str,
    ) -> bool {
        let key = (who.0, who.1.to_owned());
        if let Some(first) = self.0.get(&key) {
            if &first.seen != seen || &first.anchor != anchor {
                self.0.remove(&key);
            } else if first.connection != connection
                && at.saturating_sub(first.at) >= limits::SIGHTING_GAP_SECS
            {
                self.0.remove(&key);
                return true;
            } else {
                return false;
            }
        }
        if self.0.len() < limits::TRACKED_SOURCES {
            self.0.insert(
                key,
                Sighting {
                    seen: seen.clone(),
                    anchor: anchor.clone(),
                    at,
                    connection: connection.to_owned(),
                },
            );
        }
        false
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn fingerprint(mac: u8) -> Fingerprint {
        Fingerprint {
            routers: vec![stilra_samba_admin::fingerprint::Router {
                ip: "192.168.1.1".parse().unwrap(),
                mac: Some([2, 0, 0, 0, 0, mac]),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn two_matching_sightings_on_separate_connections_apart_in_time_record() {
        let mut sightings = Sightings::default();
        let gap = limits::SIGHTING_GAP_SECS;
        let (one, key) = (fingerprint(1), Anchor::Tls(vec![1]));
        let mut see = |at, seen: &Fingerprint, anchor: &Anchor, conn: &str| {
            sightings.confirm(at, (1000, "wifi:x"), (seen, anchor), conn)
        };
        assert!(!see(100, &one, &key, "/c/1"));
        // Same connection, however late, or too soon on another: not yet.
        assert!(!see(100 + gap, &one, &key, "/c/1"));
        assert!(!see(101, &one, &key, "/c/2"));
        assert!(see(100 + gap, &one, &key, "/c/2"));
        // Recorded: the pair starts over.
        assert!(!see(100 + gap, &one, &key, "/c/3"));
    }

    #[test]
    fn a_mismatch_between_sightings_records_nothing_and_starts_over() {
        let mut sightings = Sightings::default();
        let gap = limits::SIGHTING_GAP_SECS;
        let anchor = Anchor::Tls(vec![1]);
        let mut see = |at, mac, anchor: &Anchor, conn: &str| {
            sightings.confirm(at, (1000, "wifi:x"), (&fingerprint(mac), anchor), conn)
        };
        assert!(!see(0, 9, &anchor, "/c/1"));
        // The evil twin first, the real router later: nothing is pinned.
        assert!(!see(gap, 1, &anchor, "/c/2"));
        assert!(!see(2 * gap, 1, &Anchor::None, "/c/3"));
        assert!(see(3 * gap, 1, &Anchor::None, "/c/4"));
    }
}
