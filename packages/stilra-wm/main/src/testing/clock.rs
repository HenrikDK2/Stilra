//! The process's virtual clock, frozen and driven by the fixture.
//!
//! `stilra-sys` reads the clock page (layout in `libs/platform/sys/runtime/src/vclock.rs`) once
//! per process from `STILRA_VCLOCK`, before the first timer or clock read. A test process
//! that lacks it re-executes itself with a fresh page (one nextest process per case), so
//! no environment is mutated while threads run. [`Clock::open`] freezes the clock; skips
//! go through `stilra_sys::vclock_control`, which re-arms timers before it returns.

use std::time::Duration;
use std::{fs::File, io, os::unix::process::CommandExt, path::PathBuf, process::Command};

use stilra_sys::{shared_mapping::SharedMapping, vclock_control};

const VARIABLE: &str = "STILRA_VCLOCK";
const MAGIC: u32 = u32::from_be_bytes(*b"VCLK");
const PAGE_SIZE: usize = 8192;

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
    path: PathBuf,
}

impl Clock {
    /// Freezes this process's virtual clock; call before anything arms a timer.
    pub(super) fn open() -> io::Result<Self> {
        let path: PathBuf = std::env::var_os(VARIABLE)
            .ok_or_else(|| io::Error::other("STILRA_VCLOCK unset"))?
            .into();
        vclock_control::freeze()?;

        Ok(Self { path })
    }

    /// Skips `dt` of virtual time; timers are re-armed when this returns.
    pub(super) fn advance(&self, dt: Duration) -> io::Result<()> {
        vclock_control::advance(dt)
    }

    /// Whether a timer of this process is due and its expiry not yet consumed.
    pub(super) fn timers_due(&self) -> io::Result<bool> {
        vclock_control::timers_due()
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.path) {
            stilra_log::warn!("remove virtual clock page {}: {error}", self.path.display());
        }
    }
}
