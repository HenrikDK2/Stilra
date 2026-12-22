//! Releases the wm's page-table entries for client SHM pools that went quiet.
//!
//! Reading a commit through the pool mapping leaves the client's pages in the wm's RSS
//! and PSS. While a client keeps committing they stay mapped, so no commit pays a
//! refault. One timer period after the first read, and each period while reads go on,
//! pools not read for a whole period are unmapped here; the file keeps its contents.

use std::sync::{Arc, Weak};

use stilra_sys::{event::Timer, memory::Mapping};

use crate::state::State;

pub(crate) const TOKEN: u64 = 20;
const _: () = assert!(TOKEN == crate::capture::IDLE_PAGES + 1);
/// A pool is released between one and two periods after its last read.
// PERF: Evict quiet client SHM page-table entries after 3–6 s instead of 15–30 s
// so hidden/idle windows drop compositor SHM PSS promptly.
const PERIOD_NS: u64 = 3_000_000_000;
/// Small pools (panels, notifications, cursors) stay mapped to avoid periodic refaults.
const MIN_DISCARD_BYTES: usize = 1 << 20;
/// Keep a small allocation for ordinary pool turnover.
const TRACKED_RESERVE: usize = 32;

#[derive(Default)]
pub(crate) struct WarmPools {
    /// Every live pool mapping, and whether its pages may be resident here.
    pools: Vec<(Weak<Mapping>, bool)>,
    timer: Option<Timer>,
    armed: bool,
}

impl WarmPools {
    /// Mapped spans and the subset read since the last sweep. Neither is RSS;
    /// observing them must not consume read flags or retire a mapping.
    pub(crate) fn memory_spans(&self) -> (usize, usize) {
        self.pools
            .iter()
            .filter_map(|(pool, _)| pool.upgrade())
            .fold((0, 0), |(total, recent), map| {
                let bytes = map.mapped_bytes();
                (
                    total + bytes,
                    recent + if map.recently_read() { bytes } else { 0 },
                )
            })
    }

    pub(crate) fn track(&mut self, map: &Arc<Mapping>) {
        // A pool that was never read does not arm the timer. Remove dead
        // mappings before growing the list even in those workloads.
        if self.pools.len() == self.pools.capacity() {
            self.pools.retain(|(pool, _)| pool.strong_count() != 0);
            // Leave headroom when most entries are live so a small amount of
            // churn after a large load cannot rescan the list on every pool.
            if self.pools.len() > self.pools.capacity() / 2 || self.pools.capacity() == 0 {
                self.pools.reserve(self.pools.len().max(TRACKED_RESERVE));
            }
        }
        self.pools.push((Arc::downgrade(map), false));
    }

    /// Unmaps pools not read since the previous sweep. Returns whether any pool is still
    /// warm, which needs another sweep.
    fn sweep(&mut self) -> bool {
        let mut warm = false;

        self.pools.retain_mut(|(pool, resident)| {
            let Some(map) = pool.upgrade() else {
                return false;
            };

            if map.mapped_bytes() < MIN_DISCARD_BYTES {
                map.take_read();
                *resident = false;
            } else if map.take_read() {
                *resident = true;
            } else if std::mem::take(resident) {
                map.discard_idle_pages();
            }

            warm |= *resident;
            true
        });

        if self.pools.capacity() > self.pools.len().max(TRACKED_RESERVE) * 4 {
            self.pools
                .shrink_to((self.pools.len() * 2).max(TRACKED_RESERVE));
        }

        warm
    }
}

impl State {
    /// End of a loop turn: retire abandoned pools and time the release of quiet ones.
    pub(crate) fn settle_shm(&mut self) {
        self.shm.retirement.submit();

        if !self.shm.warm.armed && stilra_sys::memory::take_pool_read() {
            self.arm_pool_release();
        }
    }

    /// A timer that releases idle pages fired: quiet SHM pools here, or the capture
    /// targets' (`capture::IDLE_PAGES`). The main loop matches the two as one range.
    pub(crate) fn idle_pages(&mut self, token: u64) -> std::io::Result<()> {
        if token == TOKEN {
            self.release_quiet_pools();
            return Ok(());
        }

        self.capture_idle_pages_ready()
    }

    fn release_quiet_pools(&mut self) {
        let warm = &mut self.shm.warm;
        warm.armed = false;

        if let Some(timer) = &warm.timer
            && let Err(error) = timer.consume_shared()
        {
            stilra_log::warn!("shm", "cannot read the pool release timer: {error}");
        }

        // Reads during the period are counted by the sweep, not by the next turn.
        stilra_sys::memory::take_pool_read();

        if warm.sweep() {
            self.arm_pool_release();
        }
    }

    fn arm_pool_release(&mut self) {
        let warm = &mut self.shm.warm;

        let armed = match &warm.timer {
            Some(timer) => timer.set(PERIOD_NS),
            None => Timer::registered(&self.sync.poll, TOKEN).and_then(|timer| {
                timer.set(PERIOD_NS)?;
                warm.timer = Some(timer);
                Ok(())
            }),
        };

        match armed {
            Ok(()) => warm.armed = true,
            // Pools stay mapped, as before this release existed.
            Err(error) => stilra_log::warn!("shm", "cannot time the pool release: {error}"),
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use stilra_sys::memory::anonymous_file;

    fn resident_kib(map_len: usize) -> usize {
        let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap();
        let mut lines = smaps.lines();
        let wanted = format!("{} kB", map_len / 1024);

        while let Some(line) = lines.next() {
            if line.contains("r--s") && lines.next().is_some_and(|size| size.ends_with(&wanted)) {
                let rss = lines.find(|line| line.starts_with("Rss:")).unwrap();
                return rss.split_whitespace().nth(1).unwrap().parse().unwrap();
            }
        }

        panic!("mapping of {map_len} bytes not found");
    }

    #[stilra_unit::test]
    fn quiet_pools_are_unmapped_one_sweep_after_their_last_read() {
        // An unusual size identifies this mapping in smaps.
        const LEN: usize = 773 * 4096;
        let file = anonymous_file().unwrap();
        file.set_len(LEN as u64).unwrap();
        std::fs::write(
            format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&file)),
            vec![7; LEN],
        )
        .unwrap();
        let map = Arc::new(Mapping::new(&file, LEN).unwrap());
        let mut warm = WarmPools::default();
        warm.track(&map);
        let mut copy = vec![0; LEN];
        let read = |copy: &mut [u8]| assert!(map.copy_rows(0, LEN, copy, LEN, LEN, 1));

        assert!(!warm.sweep(), "an unread pool needs no sweep");
        read(&mut copy);
        assert_eq!(resident_kib(LEN), LEN / 1024);
        assert!(warm.sweep(), "read in this period: warm, kept");
        assert_eq!(resident_kib(LEN), LEN / 1024);
        read(&mut copy);
        assert!(warm.sweep(), "read again: still kept");
        assert_eq!(resident_kib(LEN), LEN / 1024);
        assert!(
            !warm.sweep(),
            "a full quiet period: released, nothing left to sweep"
        );
        assert_eq!(resident_kib(LEN), 0);
        read(&mut copy);
        assert_eq!(
            copy[LEN - 1],
            7,
            "the pool stays readable after the release"
        );
        drop(map);
        warm.sweep();
        assert!(warm.pools.is_empty(), "dead pools leave the list");
    }

    #[stilra_unit::test]
    fn unread_pool_churn_reuses_tracking_space_without_a_timer() {
        let file = anonymous_file().unwrap();
        file.set_len(4096).unwrap();
        let mut warm = WarmPools::default();
        let survivor = Arc::new(Mapping::new(&file, 4096).unwrap());
        warm.track(&survivor);

        for _ in 0..1024 {
            let map = Arc::new(Mapping::new(&file, 4096).unwrap());
            warm.track(&map);
        }

        assert_eq!(Arc::weak_count(&survivor), 1);
        assert!(warm.pools.len() <= TRACKED_RESERVE);
    }

    #[stilra_unit::test]
    fn memory_observation_keeps_read_flags_and_pool_owners() {
        let file = anonymous_file().unwrap();
        file.set_len(4096).unwrap();
        stilra_sys::memory::seal_size(&file).unwrap();
        let map = Arc::new(Mapping::new(&file, 4096).unwrap());
        let mut warm = WarmPools::default();
        warm.track(&map);
        assert_eq!(warm.memory_spans(), (4096, 0));
        assert_eq!(map.image(0, 4, 4, 1).unwrap(), &[0; 4]);
        assert_eq!(warm.memory_spans(), (4096, 4096));
        assert_eq!(warm.memory_spans(), (4096, 4096));
        assert!(map.recently_read());
        assert_eq!(Arc::strong_count(&map), 1);
        assert_eq!(warm.pools.len(), 1);
        assert!(!warm.armed);
    }

    #[stilra_unit::test]
    fn sweep_releases_tracking_capacity_after_a_burst() {
        let file = anonymous_file().unwrap();
        file.set_len(4096).unwrap();
        let mut warm = WarmPools::default();
        let pools: Vec<_> = (0..256)
            .map(|_| Arc::new(Mapping::new(&file, 4096).unwrap()))
            .collect();
        for pool in &pools {
            warm.track(pool);
        }
        assert_eq!(warm.pools.len(), pools.len());
        drop(pools);

        assert!(!warm.sweep());
        assert!(warm.pools.is_empty());
        assert!(warm.pools.capacity() <= TRACKED_RESERVE);
    }

    #[stilra_unit::test]
    fn small_pools_stay_resident_without_rearming_the_timer() {
        const LEN: usize = 127 * 4096;
        const {
            assert!(LEN < MIN_DISCARD_BYTES);
        }
        let file = anonymous_file().unwrap();
        file.set_len(LEN as u64).unwrap();
        std::fs::write(
            format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&file)),
            vec![3; LEN],
        )
        .unwrap();
        let map = Arc::new(Mapping::new(&file, LEN).unwrap());
        let mut warm = WarmPools::default();
        warm.track(&map);
        let mut copy = vec![0; LEN];
        assert!(map.copy_rows(0, LEN, &mut copy, LEN, LEN, 1));
        assert_eq!(resident_kib(LEN), LEN / 1024);
        assert!(
            !warm.sweep(),
            "small pool must not keep the sweep timer armed"
        );
        assert_eq!(resident_kib(LEN), LEN / 1024, "small pool stays resident");
    }

    #[stilra_unit::test]
    fn lazy_udmabuf_pool_stays_unmapped_in_warm_pools_until_cpu_read() {
        const LEN: usize = 769 * 4096;
        let file = Arc::new(anonymous_file().unwrap());
        file.set_len(LEN as u64).unwrap();
        std::fs::write(
            format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&*file)),
            vec![9; LEN],
        )
        .unwrap();

        let map = Arc::new(Mapping::lazy(file, LEN).unwrap());
        let mut warm = WarmPools::default();
        warm.track(&map);

        // Zero-copy udmabuf path never touches CPU mapping: 0 mapped bytes, no sweep.
        assert!(!map.is_mapped());
        assert_eq!(warm.memory_spans(), (0, 0));
        assert!(!warm.sweep());
        assert!(!map.is_mapped());

        // First CPU read maps lazily, becomes tracked by WarmPools, and evicts on quiet sweep.
        let mut copy = vec![0; LEN];
        assert!(map.copy_rows(0, LEN, &mut copy, LEN, LEN, 1));
        assert!(map.is_mapped());
        assert_eq!(warm.memory_spans(), (LEN, LEN));
        assert_eq!(resident_kib(LEN), LEN / 1024);
        assert!(warm.sweep(), "read in this period stays warm");
        assert!(!warm.sweep(), "quiet period evicts resident pages");
        assert_eq!(resident_kib(LEN), 0);
    }
}
