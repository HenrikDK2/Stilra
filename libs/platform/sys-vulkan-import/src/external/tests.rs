#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::io::Write;

#[test]
fn unsignalled_fence_blocks_pixels_and_recycle_even_when_sync_file_is_readable() {
    let device = match Device::open(0) {
        Ok(device) => Rc::new(device),
        Err(error) => {
            eprintln!("skipped: no Vulkan device: {error}");
            return;
        }
    };

    let proc = device.instance().functions().device_proc;
    // SAFETY: the instance's own lookup and the live device.
    let functions = match unsafe { CopyFns::load(proc, device.device()) } {
        Ok(functions) => functions,
        Err(error) => {
            eprintln!("skipped: external copy functions unavailable: {error}");
            return;
        }
    };
    let mut work = Work {
        dev: Rc::clone(&device),
        functions,
        image: null_mut(),
        image_mem: null_mut(),
        plane_mem: [null_mut(); 3],
        buffer: null_mut(),
        buffer_mem: null_mut(),
        host: Some(host::Mapping::new(64, 4096, 4096).unwrap()),
        cmd: null_mut(),
        fence: null_mut(),
        incoming: [null_mut(); MAX_MODIFIER_PLANES],
        waiting: 0,
        outgoing: null_mut(),
        pending: false,
    };
    work.create_completion_objects().unwrap();
    // Fence was created unsignalled; mark pending as if submitted to the queue.
    work.pending = true;

    // A readable completion fd simulates a sync_file that signalled before the
    // host fence wait made device writes visible.
    let (reader, mut writer) = std::io::pipe().unwrap();
    writer.write_all(&[1]).unwrap();
    let copy = Copy {
        work,
        completion: OwnedFd::from(reader),
        stride: 16,
        len: 64,
    };

    assert!(
        stilra_sys_dmabuf::dmabuf::sync_file_ready(copy.completion()).unwrap(),
        "test fixture requires a POLLIN-ready completion fd"
    );
    assert!(
        copy.pixels().unwrap().is_none(),
        "pixels() exposed host buffer while submission fence is unsignalled"
    );

    // Shrink the fence wait bound so Work::drop inside recycle() times out in 20 ms
    // and leaks rather than blocking for 2 s.
    device.wedged().record(super::super::VK_TIMEOUT);
    assert!(
        copy.wait_pixels().is_err(),
        "a synchronous read must wait on the host fence"
    );
    assert!(
        copy.recycle().is_none(),
        "recycle() returned host buffer while submission fence is unsignalled"
    );
}

#[test]
fn every_producer_fence_slot_waits_at_all_commands() {
    // VK_PIPELINE_STAGE_ALL_COMMANDS_BIT from vulkan_core.h.
    assert_eq!(submit::WAIT_STAGES, [0x1_0000; MAX_MODIFIER_PLANES]);
}
