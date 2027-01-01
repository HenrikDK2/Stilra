//! A dump whose fence times out must not free the staging buffer the device writes.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use crate::prelude::*;
use crate::vk::{Canvas, Device, QuadPipelines, test_hooks};
use std::rc::Rc;

#[test]
fn timed_out_dump_parks_its_staging_until_the_fence_signals() {
    let device = match Device::open(0) {
        Ok(device) => Rc::new(device),
        Err(error) => {
            eprintln!("skipped: no Vulkan device: {error}");
            return;
        }
    };

    let mut graphics = QuadPipelines::new(device).unwrap();
    test_hooks::hook_pipelines(&mut graphics);
    let graphics = Rc::new(graphics);
    // SAFETY: the canvas is private to this function or test.
    let mut canvas = unsafe { Canvas::new(graphics, 32, 32) }.unwrap();
    drop(canvas.begin().unwrap().submit().unwrap());
    canvas.reap_completed().unwrap();

    // The pre-submit wait is a no-op on a confirmed slot; the post-submit wait in
    // `await_dump` hits the injected timeout while the transfer is in flight.
    test_hooks::fail_next_wait();
    let error = canvas
        .dump()
        .expect_err("dump must report the fence timeout");

    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(
        canvas.slot.has_unfinished_read(),
        "staging the device still writes was freed"
    );

    // Once the real fence completes, reaping releases the parked staging and a
    // subsequent dump succeeds.
    canvas.reap_completed().unwrap();
    assert!(!canvas.slot.has_unfinished_read());
    assert_eq!(canvas.dump().unwrap().len(), 32 * 32 * 4);
}
