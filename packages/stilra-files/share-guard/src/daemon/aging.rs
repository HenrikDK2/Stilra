//! A router's proof holds for [`limits::REPROBE_SECS`], not for the whole
//! connection: then it is asked again. Until the new answer arrives the old
//! proof still counts; only a proven mismatch, or attempts that keep
//! failing, close the network.
use std::collections::BTreeMap;
use stilra_samba_admin::fingerprint::Anchor;
use stilra_share_guard::limits;

/// What the guard keeps per answered probe: `None` while asking, then the
/// answer (itself `None` when the attempt failed).
pub type Proofs<K> = BTreeMap<K, Option<Option<Anchor>>>;

pub struct Aging<K> {
    at: BTreeMap<K, u64>,
    stale: BTreeMap<K, Option<Anchor>>,
}

impl<K: Ord + Clone> Default for Aging<K> {
    fn default() -> Self {
        Self {
            at: BTreeMap::new(),
            stale: BTreeMap::new(),
        }
    }
}

impl<K: Ord + Clone> Aging<K> {
    /// A fresh answer replaces any stale one.
    pub fn proved(&mut self, key: &K, now: u64) {
        self.at.insert(key.clone(), now);
        self.stale.remove(key);
    }

    /// The expired proof that still stands while `key` is asked again.
    pub fn stale(&self, key: &K) -> Option<&Option<Anchor>> {
        self.stale.get(key)
    }

    pub fn is_stale(&self, key: &K) -> bool {
        self.stale.contains_key(key)
    }

    /// Re-asking kept failing: the old proof no longer counts.
    pub fn give_up(&mut self, key: &K) {
        self.stale.remove(key);
    }

    /// A reload starts over: expired proofs no longer count.
    pub fn forget_stale(&mut self) {
        self.stale.clear();
    }

    pub fn retain(&mut self, keep: impl Fn(&K) -> bool) {
        self.at.retain(|k, _| keep(k));
        self.stale.retain(|k, _| keep(k));
    }

    /// Move proofs older than the limit from `proofs` to stale; seconds until
    /// the next one expires, if any.
    pub fn expire(&mut self, now: u64, proofs: &mut Proofs<K>) -> Option<u64> {
        let old: Vec<K> = self
            .at
            .iter()
            .filter(|(_, at)| now.saturating_sub(**at) >= limits::REPROBE_SECS)
            .map(|(key, _)| key.clone())
            .collect();
        for key in old {
            self.at.remove(&key);
            if let Some(Some(answer)) = proofs.remove(&key) {
                self.stale.insert(key, answer);
            }
        }
        self.at
            .values()
            .map(|at| (at + limits::REPROBE_SECS).saturating_sub(now).max(1))
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proof_expires_but_counts_until_the_new_answer() {
        let mut aging = Aging::<u8>::default();
        let mut proofs = Proofs::new();
        let key = Anchor::Tls(vec![1]);
        proofs.insert(1, Some(Some(key.clone())));
        aging.proved(&1, 100);
        let wait = limits::REPROBE_SECS;
        assert_eq!(aging.expire(100 + wait - 1, &mut proofs), Some(1));
        assert!(proofs.contains_key(&1) && !aging.is_stale(&1));
        assert_eq!(aging.expire(100 + wait, &mut proofs), None);
        assert!(!proofs.contains_key(&1));
        assert_eq!(aging.stale(&1), Some(&Some(key)));
        // The new answer ends the stale one; giving up drops it.
        aging.proved(&1, 100 + wait);
        assert!(!aging.is_stale(&1));
        proofs.insert(1, Some(Some(Anchor::None)));
        aging.expire(100 + 2 * wait, &mut proofs);
        aging.give_up(&1);
        assert_eq!(aging.stale(&1), None);
        aging.expire(100 + 3 * wait, &mut proofs);
        aging.forget_stale();
        assert!(!aging.is_stale(&1));
    }
}
