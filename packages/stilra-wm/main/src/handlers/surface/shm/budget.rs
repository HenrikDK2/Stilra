//! Per-client caps on shm pools, mapped bytes and live buffers.
//!
//! A charge lives as long as the resource it pays for: a pool's fd stays charged
//! while any of its buffers exists, and each mapping stays charged until its last
//! buffer is destroyed, even after the pool object itself is gone.
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use wayland_server::backend::ClientId;

pub(super) const MAX_POOLS: usize = 256;
pub(super) const MAX_BYTES: usize = 1 << 30;
pub(super) const MAX_BUFFERS: usize = 8192;
/// Multiplier for Xwayland, one client that stands for every X11 application.
pub(super) const SHARED_QUOTA: usize = 4;

#[derive(Default, Clone, Copy, PartialEq, Debug)]
struct Usage {
    pools: usize,
    bytes: usize,
    buffers: usize,
}

/// Live usage by client.
pub(super) struct Budget<K: Hash + Eq = ClientId>(Mutex<HashMap<K, Usage>>);

pub(super) static BUDGET: LazyLock<Arc<Budget>> = LazyLock::new(|| Arc::new(Budget::default()));

/// Keeps one pool fd charged.
pub(crate) struct FdLease<K: Hash + Eq + Clone = ClientId> {
    budget: Arc<Budget<K>>,
    client: K,
    quota: usize,
}

/// Keeps one mapping's bytes charged, and its fd.
pub(crate) struct MapLease<K: Hash + Eq + Clone = ClientId> {
    fd: Arc<FdLease<K>>,
    bytes: usize,
}

/// Keeps one live buffer charged, and its mapping.
pub(crate) struct BufferLease<K: Hash + Eq + Clone = ClientId> {
    map: Arc<MapLease<K>>,
}

impl<K: Hash + Eq> Default for Budget<K> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K: Hash + Eq + Clone> Budget<K> {
    fn change(&self, client: &K, update: impl FnOnce(&mut Usage) -> bool) -> bool {
        let mut map = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let usage = map.entry(client.clone()).or_default();
        let allowed = update(usage);

        if *usage == Usage::default() {
            map.remove(client);
        }

        allowed
    }

    /// Charge a new pool fd; `None` when the client has too many.
    pub(super) fn pool(self: &Arc<Self>, client: &K, quota: usize) -> Option<Arc<FdLease<K>>> {
        self.change(client, |usage| {
            let allowed = usage.pools < MAX_POOLS * quota;
            usage.pools += usize::from(allowed);
            allowed
        })
        .then(|| {
            Arc::new(FdLease {
                budget: self.clone(),
                client: client.clone(),
                quota,
            })
        })
    }
}

impl<K: Hash + Eq + Clone> FdLease<K> {
    /// Charge a mapping of `bytes`; `None` when the client's byte cap would be exceeded.
    pub(super) fn map(self: &Arc<Self>, bytes: usize) -> Option<Arc<MapLease<K>>> {
        self.budget
            .change(&self.client, |usage| {
                let allowed = usage
                    .bytes
                    .checked_add(bytes)
                    .is_some_and(|sum| sum <= MAX_BYTES * self.quota);
                usage.bytes += if allowed { bytes } else { 0 };
                allowed
            })
            .then(|| {
                Arc::new(MapLease {
                    fd: self.clone(),
                    bytes,
                })
            })
    }
}

impl<K: Hash + Eq + Clone> MapLease<K> {
    /// Charge a live buffer; `None` when the client has too many.
    pub(super) fn buffer(self: &Arc<Self>) -> Option<BufferLease<K>> {
        let fd = &self.fd;
        fd.budget
            .change(&fd.client, |usage| {
                let allowed = usage.buffers < MAX_BUFFERS * fd.quota;
                usage.buffers += usize::from(allowed);
                allowed
            })
            .then(|| BufferLease { map: self.clone() })
    }
}

impl<K: Hash + Eq + Clone> BufferLease<K> {
    /// Whether the client uses at most half of its pools, bytes and buffers. Keeping one
    /// of its buffers longer than it does itself must not cost it a later allocation.
    pub(crate) fn roomy(&self) -> bool {
        let fd = &self.map.fd;
        fd.budget.change(&fd.client, |usage| {
            usage.pools <= MAX_POOLS * fd.quota / 2
                && usage.bytes <= MAX_BYTES * fd.quota / 2
                && usage.buffers <= MAX_BUFFERS * fd.quota / 2
        })
    }
}

impl<K: Hash + Eq + Clone> Drop for FdLease<K> {
    fn drop(&mut self) {
        self.budget.change(&self.client, |usage| {
            usage.pools = usage.pools.saturating_sub(1);
            true
        });
    }
}

impl<K: Hash + Eq + Clone> Drop for MapLease<K> {
    fn drop(&mut self) {
        self.fd.budget.change(&self.fd.client, |usage| {
            usage.bytes = usage.bytes.saturating_sub(self.bytes);
            true
        });
    }
}

impl<K: Hash + Eq + Clone> Drop for BufferLease<K> {
    fn drop(&mut self) {
        let fd = &self.map.fd;
        fd.budget.change(&fd.client, |usage| {
            usage.buffers = usage.buffers.saturating_sub(1);
            true
        });
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn pool_count_is_capped_per_client_and_released() {
        let budget = Arc::new(Budget::<u32>::default());
        let held: Vec<_> = (0..MAX_POOLS)
            .map(|_| budget.pool(&1, 1).unwrap())
            .collect();

        assert!(budget.pool(&1, 1).is_none());
        assert!(budget.pool(&2, 1).is_some());
        drop(held);
        assert!(budget.pool(&1, 1).is_some());
    }

    #[stilra_unit::test]
    fn mapped_bytes_are_capped_and_overflow_safe() {
        let budget = Arc::new(Budget::<u32>::default());
        let fd = budget.pool(&1, 1).unwrap();
        let map = fd.map(MAX_BYTES).unwrap();

        assert!(fd.map(1).is_none());
        assert!(fd.map(usize::MAX).is_none());
        drop(map);
        assert!(fd.map(1).is_some());
    }

    #[stilra_unit::test]
    fn buffers_keep_pool_and_mapping_charged_after_pool_destroy() {
        let budget = Arc::new(Budget::<u32>::default());
        let mut buffers = Vec::new();

        // CreatePool, CreateBuffer, destroy the pool: the fd and mapping stay held.
        for _ in 0..MAX_POOLS {
            let fd = budget.pool(&1, 1).expect("pool within cap");
            let map = fd.map(4096).unwrap();
            buffers.push(map.buffer().unwrap());
        }

        assert!(budget.pool(&1, 1).is_none(), "leaked pools went uncharged");
        buffers.pop();
        assert!(budget.pool(&1, 1).is_some());
    }

    #[stilra_unit::test]
    fn a_client_past_half_its_budget_is_not_roomy() {
        let budget = Arc::new(Budget::<u32>::default());
        let half = budget.pool(&1, 1).unwrap().map(MAX_BYTES / 2).unwrap();
        let buffer = half.buffer().unwrap();
        assert!(buffer.roomy());
        let more = budget.pool(&1, 1).unwrap().map(1).unwrap();
        assert!(!buffer.roomy());
        drop(more);
        assert!(buffer.roomy());
        let _pools: Vec<_> = (0..MAX_POOLS / 2)
            .map(|_| budget.pool(&1, 1).unwrap())
            .collect();
        assert!(!buffer.roomy());
    }

    #[stilra_unit::test]
    fn live_buffers_are_capped() {
        let budget = Arc::new(Budget::<u32>::default());
        let map = budget.pool(&1, 1).unwrap().map(4096).unwrap();
        let held: Vec<_> = (0..MAX_BUFFERS).map(|_| map.buffer().unwrap()).collect();

        assert!(map.buffer().is_none());
        drop(held);
        assert!(map.buffer().is_some());
    }

    #[stilra_unit::test]
    fn grown_pool_fits_once_the_old_mapping_is_released() {
        let budget = Arc::new(Budget::<u32>::default());
        let fd = budget.pool(&1, 1).unwrap();
        let mut map = Some(fd.map(600 << 20).unwrap());

        // Resize 600 MiB to 700 MiB: release the old mapping before charging the new.
        drop(map.take());
        map = fd.map(700 << 20);
        assert!(map.is_some());
    }

    #[stilra_unit::test]
    fn repeated_growth_is_not_capped_by_a_lifetime_count() {
        let budget = Arc::new(Budget::<u32>::default());
        let fd = budget.pool(&1, 1).unwrap();
        let mut map = fd.map(4096).unwrap();

        for step in 2..500 {
            drop(map);
            map = fd
                .map(4096 * step)
                .expect("incremental growth must keep working");
        }
    }

    #[stilra_unit::test]
    fn shared_clients_get_a_larger_quota() {
        let budget = Arc::new(Budget::<u32>::default());
        let fd = budget.pool(&1, SHARED_QUOTA).unwrap();

        assert!(fd.map(MAX_BYTES * SHARED_QUOTA).is_some());
        assert!(budget.pool(&2, 1).unwrap().map(MAX_BYTES + 1).is_none());
    }
}
