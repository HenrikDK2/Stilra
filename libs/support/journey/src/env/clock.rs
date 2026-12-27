//! The case's virtual clock page, shared by the compositor (its owner, which freezes and
//! advances it), the harness and every app (`stilra_sys::vclock_control::freeze_shared`).
//! Layout in `libs/platform/sys/runtime/src/vclock.rs`; each process maps it from `STILRA_VCLOCK`
//! before its first clock read. Vulkan layers stay off, as the product sets them.

use std::{fs::File, io, path::Path, process::Command};
use stilra_sys::shared_mapping::SharedMapping;

const MAGIC: u32 = u32::from_be_bytes(*b"VCLK");
const PAGE_SIZE: usize = 8192;

/// Creates the page under `root` and names it (and the Vulkan setting) to `command`.
pub fn page(root: &Path, command: &mut Command) -> io::Result<()> {
    let path = root.join("vclock");
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    file.set_len(PAGE_SIZE as u64)?;
    SharedMapping::read_write(&file, PAGE_SIZE)?.store_u32(0, MAGIC)?;
    command
        .env("STILRA_VCLOCK", path)
        .env("VK_LOADER_LAYERS_DISABLE", "*");

    Ok(())
}
