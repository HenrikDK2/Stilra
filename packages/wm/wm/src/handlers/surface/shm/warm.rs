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
const PERIOD_NS: u64 = 2_000_000_000;

#[derive(Default)]
pub(crate) struct WarmPools {
    /// Every live pool mapping, and whether its pages may be resident here.
    pools: Vec<(Weak<Mapping>, bool)>,
    timer: Option<Timer>,
    armed: bool,
}

impl WarmPools {
    pub(super) fn track(&mut self, map: &Arc<Mapping>) {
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

            if map.take_read() {
                *resident = true;
            } else if std::mem::take(resident) {
                map.discard_resident_pages();
            }

            warm |= *resident;
            true
        });

        warm
    }
}

impl State {
    /// End of a loop turn: retire abandoned pools and time the release of quiet ones.
    pub(crate) fn settle_shm(&mut self) {
        self.shm_retirement.submit();

        if !self.shm_warm.armed && stilra_sys::memory::take_pool_read() {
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
        let warm = &mut self.shm_warm;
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
        let warm = &mut self.shm_warm;

        let armed = match &warm.timer {
            Some(timer) => timer.set(PERIOD_NS),
            None => Timer::registered(&self.dma_poll, TOKEN).and_then(|timer| {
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

#[cfg(test)]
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

    #[test]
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
}
