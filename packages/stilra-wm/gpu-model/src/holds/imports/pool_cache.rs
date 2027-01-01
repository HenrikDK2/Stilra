//! Pool-level udmabuf refusal cache keyed by `Arc<File>` identity.
use std::collections::HashMap;
use std::fs::File;
use std::sync::{Arc, Weak};
use stilra_sys_dmabuf::shm_route::Cause;

const PRUNE_THRESHOLD: usize = 16;

/// Caches ineligible `wl_shm_pool` backing files so newly created `wl_buffer`s
/// on the same pool skip `populated()` and `UDMABUF_CREATE` immediately.
#[derive(Default)]
pub(super) struct PoolCache {
    /// Keyed by `Arc::as_ptr` while the stored `Weak<File>` keeps the allocation
    /// address unique (ABA-free until pruned after `strong_count() == 0`).
    refused: HashMap<usize, (Weak<File>, Cause)>,
}

impl PoolCache {
    pub(super) fn get(&self, file: &Arc<File>) -> Option<Cause> {
        let key = Arc::as_ptr(file) as usize;
        let (weak, cause) = self.refused.get(&key)?;
        (std::ptr::eq(weak.as_ptr(), Arc::as_ptr(file)) && weak.strong_count() > 0)
            .then_some(*cause)
    }

    pub(super) fn refuse(&mut self, file: &Arc<File>, cause: Cause) {
        if self.refused.len() >= PRUNE_THRESHOLD {
            self.prune();
        }

        let key = Arc::as_ptr(file) as usize;
        self.refused.insert(key, (Arc::downgrade(file), cause));
    }

    pub(super) fn prune(&mut self) {
        self.refused.retain(|_, (weak, _)| weak.strong_count() > 0);
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
mod tests {
    use super::*;
    use stilra_sys::memory::anonymous_file;
    use stilra_sys_dmabuf::shm_route::Step;

    #[test]
    fn caches_refusal_per_shared_pool_arc_and_prunes_dead_pools() {
        let mut cache = PoolCache::default();
        let pool_a = Arc::new(anonymous_file().unwrap());
        let pool_a_dup = pool_a.clone();
        let pool_b = Arc::new(anonymous_file().unwrap());
        let cause = Cause::new(Step::Populated, 0);

        assert_eq!(cache.get(&pool_a), None);
        cache.refuse(&pool_a, cause);

        assert_eq!(cache.get(&pool_a), Some(cause));
        assert_eq!(cache.get(&pool_a_dup), Some(cause));
        assert_eq!(cache.get(&pool_b), None);

        drop(pool_a);
        assert_eq!(cache.get(&pool_a_dup), Some(cause));

        drop(pool_a_dup);
        cache.prune();
        assert!(cache.refused.is_empty());
    }

    #[test]
    fn refuses_grow_triggers_pruning_past_threshold() {
        let mut cache = PoolCache::default();
        let cause = Cause::new(Step::Populated, 0);

        for _ in 0..PRUNE_THRESHOLD {
            let pool = Arc::new(anonymous_file().unwrap());
            cache.refuse(&pool, cause);
        }

        let survivor = Arc::new(anonymous_file().unwrap());
        cache.refuse(&survivor, cause);
        assert_eq!(cache.refused.len(), 1);
        assert_eq!(cache.get(&survivor), Some(cause));
    }
}
