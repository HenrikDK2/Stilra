use super::SharedMapping;
use crate::memory::{anonymous_file, seal_size};
use std::os::unix::process::ExitStatusExt;
use std::process::Command;

const PAGE: usize = 4096;

/// Unsealed two-page memfd filled with 7, mapped read-write.
fn unsealed() -> (std::fs::File, SharedMapping) {
    let file = anonymous_file().unwrap();
    file.set_len(2 * PAGE as u64).unwrap();
    let map = SharedMapping::read_write(&file, 2 * PAGE).unwrap();
    map.write(0, &[7; 2 * PAGE]).unwrap();
    (file, map)
}

/// Rerun test `name` in a child process with `CHILD` set; returns its status and stderr.
fn child(name: &str) -> (std::process::ExitStatus, String) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("STILRA_SHARED_MAPPING_TEST_CHILD", "1")
        .output()
        .unwrap();
    (
        output.status,
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn in_child() -> bool {
    std::env::var_os("STILRA_SHARED_MAPPING_TEST_CHILD").is_some()
}

#[test]
fn every_access_to_a_truncated_unsealed_file_fails_instead_of_sigbus() {
    let (file, map) = unsealed();
    let mut bytes = [0; 8];
    map.read(PAGE, &mut bytes).unwrap();
    assert_eq!(bytes, [7; 8]);

    file.set_len(0).unwrap();

    assert!(map.read(PAGE, &mut bytes).is_err(), "read of a lost page");
    assert!(map.load_u32(PAGE).is_err());
    assert!(map.load_u64(0).is_err());
    assert!(map.write(0, &[1]).is_err());
    assert!(map.store_u32(0, 1).is_err());
    assert!(map.store_u64(0, 1).is_err());
    assert!(map.compare_exchange_u32(0, 0, 1).is_err());
    assert!(map.swap_u32(0, 1).is_err());
    assert!(map.fetch_sub_u32(0, 1).is_err());

    // The replacement zero pages must never pass for the peer's bytes, even after the
    // file grows back.
    file.set_len(2 * PAGE as u64).unwrap();
    assert!(map.read(0, &mut bytes).is_err());
    assert!(map.load_u32(0).is_err());
}

#[test]
fn a_fault_under_the_caller_guard_poisons_later_accesses() {
    let (file, map) = unsealed();
    let guard = map.guard().unwrap();
    file.set_len(0).unwrap();
    // Faults inside the caller's batch guard; the access guard may take it instead.
    let inner = map.write(PAGE, &[1; 16]);
    assert!(guard.finish().is_err() || inner.is_err());
    assert!(map.read(0, &mut [0; 4]).is_err());
}

#[test]
fn size_sealed_files_are_read_without_a_guard() {
    let file = anonymous_file().unwrap();
    file.set_len(PAGE as u64).unwrap();
    seal_size(&file).unwrap();
    let map = SharedMapping::read_write(&file, PAGE).unwrap();
    assert!(map.sealed);
    assert!(file.set_len(0).is_err(), "seal must refuse the shrink");
    map.store_u32(0, 9).unwrap();
    assert_eq!(map.load_u32(0).unwrap(), 9);

    let (_file, unsealed) = unsealed();
    assert!(!unsealed.sealed);
}

unsafe extern "C" {
    fn write(fd: i32, buffer: *const std::ffi::c_void, count: usize) -> isize;
}

/// Async-signal-safe console hook stand-in: marks stderr.
fn marker() {
    // SAFETY: a 7-byte static buffer written to stderr; write(2) is async-signal-safe.
    unsafe { write(2, c"RESTORE".as_ptr().cast(), 7) };
}

#[test]
fn console_fault_handlers_keep_guards_armed() {
    if !in_child() {
        let (status, stderr) =
            child("shared_mapping::tests::console_fault_handlers_keep_guards_armed");
        assert!(
            status.success(),
            "guarded truncation killed the child: {status:?} {stderr}"
        );
        return;
    }

    // A guard installs the SIGBUS handler first, as when the wm maps a client pool
    // before taking the console.
    let (file, map) = unsealed();
    drop(map.guard().unwrap());
    crate::event::install_fault_handlers(marker).unwrap();

    file.set_len(0).unwrap();
    assert!(map.write(0, &[1; 8]).is_err());
    assert!(map.read(PAGE, &mut [0; 8]).is_err());
}

#[test]
fn unguarded_sigbus_still_reaches_the_console_handler() {
    if !in_child() {
        let (status, stderr) =
            child("shared_mapping::tests::unguarded_sigbus_still_reaches_the_console_handler");
        assert_eq!(
            status.signal(),
            Some(7),
            "child must die of SIGBUS: {stderr}"
        );
        assert!(
            stderr.contains("RESTORE"),
            "console restore hook skipped: {stderr}"
        );
        return;
    }

    let (file, map) = unsealed();
    drop(map.guard().unwrap());
    crate::event::install_fault_handlers(marker).unwrap();

    let raw = crate::memory::anonymous_file().unwrap();
    raw.set_len(PAGE as u64).unwrap();
    // SAFETY: a fresh shared mapping of one page of `raw`, never unmapped in this child.
    let page = unsafe {
        crate::syscall::mmap(
            std::ptr::null_mut(),
            PAGE,
            crate::syscall::PROT_READ,
            crate::syscall::MAP_SHARED,
            std::os::fd::AsRawFd::as_raw_fd(&raw),
            0,
        )
    };
    assert_ne!(page as usize, crate::syscall::MAP_FAILED);
    raw.set_len(0).unwrap();
    // SAFETY: deliberately touches the truncated page to raise an unguarded SIGBUS.
    let byte = unsafe { std::ptr::read_volatile(page.cast::<u8>()) };
    drop((file, byte));
    unreachable!("unguarded SIGBUS returned");
}
