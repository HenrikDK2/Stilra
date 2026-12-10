//! Drives `stilra-sys`'s virtual clock from inside the test process.
//!
//! The clock page (layout in `libs/platform/sys/src/vclock.rs`) is read once per
//! process from `STILRA_VCLOCK`, before the first timer or clock read. A test process
//! that lacks it re-executes itself with a fresh page (one nextest process per case),
//! so no environment is mutated while threads run. Virtual time is CLOCK_MONOTONIC
//! plus the page offset: [`Clock::advance`] raises the offset and wakes the page's
//! helper thread, which re-arms this process's timers against it.

use std::{
    fs::File,
    io,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

use stilra_sys::shared_mapping::SharedMapping;

const VARIABLE: &str = "STILRA_VCLOCK";
const MAGIC: u32 = u32::from_be_bytes(*b"VCLK");
const PAGE_SIZE: usize = 8192;
const GENERATION: usize = 4;
const OFFSET: usize = 8;
const SLOTS: usize = 64;
const SLOT_SIZE: usize = 16;

/// Makes sure this process runs under its own virtual clock page with Vulkan layers
/// off (as `gpu::Selection::prepare` does for the product), re-executing it otherwise.
pub(super) fn ensure_process_env() -> io::Result<()> {
    let ready = std::env::var_os(VARIABLE).is_some()
        && std::env::var_os("VK_LOADER_LAYERS_DISABLE").as_deref() == Some("*".as_ref());

    if ready {
        return Ok(());
    }

    let page = page_path();
    let context =
        |what: &str, error: io::Error| io::Error::new(error.kind(), format!("{what}: {error}"));
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&page)
        .map_err(|e| context(&format!("create {}", page.display()), e))?;
    file.set_len(PAGE_SIZE as u64)?;
    SharedMapping::read_write(&file, PAGE_SIZE)
        .and_then(|page| page.store_u32(0, MAGIC))
        .map_err(|e| context("map the clock page", e))?;
    let exe = std::env::current_exe()?;
    let error = Command::new(&exe)
        .args(std::env::args_os().skip(1))
        .env(VARIABLE, &page)
        .env("VK_LOADER_LAYERS_DISABLE", "*")
        .exec();

    Err(context(&format!("re-execute {}", exe.display()), error))
}

fn page_path() -> PathBuf {
    std::env::temp_dir().join(format!("wm-fixture-vclock-{}", std::process::id()))
}

pub(super) struct Clock {
    page: SharedMapping,
    waker: super::futex::Waker,
    path: PathBuf,
}

impl Clock {
    pub(super) fn open() -> io::Result<Self> {
        let path: PathBuf = std::env::var_os(VARIABLE)
            .ok_or_else(|| io::Error::other("STILRA_VCLOCK unset"))?
            .into();
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)?;
        let page = SharedMapping::read_write(&file, PAGE_SIZE)?;
        let waker = super::futex::Waker::new(&file, PAGE_SIZE)?;

        Ok(Self { page, waker, path })
    }

    /// Virtual now, as the compositor reads it.
    pub(super) fn now(&self) -> u64 {
        stilra_sys::time::monotonic_ns()
    }

    /// Skips `dt` of virtual time and wakes the helper that re-arms the timers.
    pub(super) fn advance(&self, dt: Duration) -> io::Result<()> {
        if dt.is_zero() {
            return Ok(());
        }

        let offset = self.page.load_u64(OFFSET)? + dt.as_nanos() as u64;
        self.page.store_u64(OFFSET, offset)?;
        let generation = self.page.load_u32(GENERATION)?.wrapping_add(1);
        self.page.store_u32(GENERATION, generation)?;

        self.waker.wake_all(GENERATION)
    }

    /// Whether a timer of this process is due at virtual now (armed, not yet consumed).
    pub(super) fn timers_due(&self) -> io::Result<bool> {
        let now = self.now();
        let pid = std::process::id();

        for slot in 0..(PAGE_SIZE - SLOTS) / SLOT_SIZE {
            let at = SLOTS + slot * SLOT_SIZE;

            if self.page.load_u32(at)? == pid {
                let deadline = self.page.load_u64(at + 8)?;
                return Ok(deadline != 0 && deadline <= now);
            }
        }

        Ok(false)
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Spins until `ready` or `limit` of real time passed; returns whether it got ready.
pub(super) fn spin_until(limit: Duration, mut ready: impl FnMut() -> bool) -> bool {
    let start = Instant::now();

    while !ready() {
        if start.elapsed() > limit {
            return false;
        }

        std::thread::yield_now();
    }

    true
}
