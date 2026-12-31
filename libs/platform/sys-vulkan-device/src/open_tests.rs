#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::Device;
use stilra_sys_vulkan_ffi::llvm_trim::{release, release_radeon};
use stilra_sys_vulkan_ffi::loader::Library;

/// Lavapipe opens without the loader where it is installed (CI and cloud hosts).
#[test]
fn lavapipe_opens_without_the_loader() {
    if Library::driver(0).is_err() {
        return;
    }

    let device = Device::open_without_loader(0, false).unwrap();
    assert_eq!(device.loader(), "icd");
}

#[test]
fn pageout_shrinks_resident_llvm_on_lavapipe_host() {
    let Ok(device) = Device::open(0) else {
        return;
    };
    let (before, after) = release("test-driver");
    println!("libLLVM resident {before} KiB -> {after} KiB");
    drop(device);

    assert!(after <= before);
    assert_eq!(release("llvmpipe"), (0, 0), "lavapipe keeps its pages");
    assert_eq!(release_radeon("llvmpipe"), 0, "lavapipe skips radeon trim");
}
