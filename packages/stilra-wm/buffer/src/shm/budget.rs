//! Per-client caps on shm pools, mapped bytes and live buffers.
//!
//! A charge lives as long as the resource it pays for: a pool's fd stays charged
//! while any of its buffers exists, and each mapping stays charged until its last
//! buffer is destroyed, even after the pool object itself is gone.
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use wayland_server::backend::ClientId;

pub const MAX_POOLS: usize = 256;
pub const MAX_BYTES: usize = 1 << 30;
pub const MAX_BUFFERS: usize = 8192;
/// Multiplier for Xwayland, one client that stands for every X11 application.
pub const SHARED_QUOTA: usize = 4;

#[derive(Default, Clone, Copy, PartialEq, Debug)]
struct Usage {
    pools: usize,
    bytes: usize,
    buffers: usize,
}

/// Test builds run many displays in one process, and each numbers its clients alike: one
/// test's pools would be charged to another's. A display stays on its thread.
#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
struct Scope(#[cfg(feature = "testing")] Option<std::thread::ThreadId>);

impl Scope {
    fn current() -> Self {
        Self(
            #[cfg(feature = "testing")]
            Some(std::thread::current().id()),
        )
    }
}

/// Live usage by client.
pub struct Budget<K: Hash + Eq = ClientId>(Mutex<HashMap<(Scope, K), Usage>>);

pub static BUDGET: LazyLock<Arc<Budget>> = LazyLock::new(|| Arc::new(Budget::default()));

/// Keeps one pool fd charged.
pub struct FdLease<K: Hash + Eq + Clone = ClientId> {
    budget: Arc<Budget<K>>,
    client: K,
    scope: Scope,
    quota: usize,
}

/// Keeps one mapping's bytes charged, and its fd.
pub struct MapLease<K: Hash + Eq + Clone = ClientId> {
    fd: Arc<FdLease<K>>,
    bytes: usize,
}

/// Keeps one live buffer charged, and its mapping.
pub struct BufferLease<K: Hash + Eq + Clone = ClientId> {
    map: Arc<MapLease<K>>,
}

impl<K: Hash + Eq> Default for Budget<K> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K: Hash + Eq + Clone> Budget<K> {
    fn change(&self, scope: Scope, client: &K, update: impl FnOnce(&mut Usage) -> bool) -> bool {
        let mut map = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (scope, client.clone());
        let usage = map.entry(key.clone()).or_default();
        let allowed = update(usage);

        if *usage == Usage::default() {
            map.remove(&key);
        }

        allowed
    }

    /// Charge a new pool fd; `None` when the client has too many.
    pub fn pool(self: &Arc<Self>, client: &K, quota: usize) -> Option<Arc<FdLease<K>>> {
        let scope = Scope::current();
        self.change(scope, client, |usage| {
            let allowed = usage.pools < MAX_POOLS * quota;
            usage.pools += usize::from(allowed);
            allowed
        })
        .then(|| {
            Arc::new(FdLease {
                budget: self.clone(),
                client: client.clone(),
                scope,
                quota,
            })
        })
    }
}

impl<K: Hash + Eq + Clone> FdLease<K> {
    /// Charge a mapping of `bytes`; `None` when the client's byte cap would be exceeded.
    pub fn map(self: &Arc<Self>, bytes: usize) -> Option<Arc<MapLease<K>>> {
        self.budget
            .change(self.scope, &self.client, |usage| {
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
    pub fn buffer(self: &Arc<Self>) -> Option<BufferLease<K>> {
        let fd = &self.fd;
        fd.budget
            .change(fd.scope, &fd.client, |usage| {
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
    pub fn roomy(&self) -> bool {
        let fd = &self.map.fd;
        fd.budget.change(fd.scope, &fd.client, |usage| {
            usage.pools <= MAX_POOLS * fd.quota / 2
                && usage.bytes <= MAX_BYTES * fd.quota / 2
                && usage.buffers <= MAX_BUFFERS * fd.quota / 2
        })
    }
}

impl<K: Hash + Eq + Clone> Drop for FdLease<K> {
    fn drop(&mut self) {
        self.budget.change(self.scope, &self.client, |usage| {
            usage.pools = usage.pools.saturating_sub(1);
            true
        });
    }
}

impl<K: Hash + Eq + Clone> Drop for MapLease<K> {
    fn drop(&mut self) {
        self.fd
            .budget
            .change(self.fd.scope, &self.fd.client, |usage| {
                usage.bytes = usage.bytes.saturating_sub(self.bytes);
                true
            });
    }
}

impl<K: Hash + Eq + Clone> Drop for BufferLease<K> {
    fn drop(&mut self) {
        let fd = &self.map.fd;
        fd.budget.change(fd.scope, &fd.client, |usage| {
            usage.buffers = usage.buffers.saturating_sub(1);
            true
        });
    }
}

#[cfg(test)]
mod tests;
