//! Real scanout bookkeeping with fake imports, without a DRM or Vulkan device.
use crate::state::State;
use scanout::request::{Assignment, Prop};
use std::io;
use std::os::fd::AsFd;
use std::rc::Rc;
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_buffer::shm::Buffer;
use wm_gpu_frame::scanout;
use wm_gpu_frame::scanout::Device;
use wm_gpu_frame::scanout::FakeDevice;
use wm_gpu_frame::scanout::FbSource;
use wm_gpu_frame::scanout::Scanout;
use wm_scanout_model::retirement::{Retired, clear_held, hold, hold_owned, modeset, owned_modeset};

fn imported(
    scanout: &mut Scanout,
    device: &mut FakeDevice,
    handle: &wayland_server::DisplayHandle,
    client: &wayland_server::Client,
) -> Vec<u32> {
    let file = stilra_sys::memory::anonymous_file().unwrap();
    let mut planes = [None; 4];
    planes[0] = Some((file.as_fd(), 0, 64 * 4));
    let image = FbSource {
        width: 64,
        height: 32,
        format: *b"XR24",
        modifier: 0,
        planes,
    };
    let framebuffers: Vec<_> = (0..3)
        .map(|_| {
            let buffer = client
                .create_resource::<WlBuffer, _, State>(handle, 1, Buffer::test_shm(client, 64, 32))
                .unwrap();
            scanout.imports.fb(device, &buffer, &image, &[]).unwrap()
        })
        .collect();

    let request = |fb| {
        [
            Assignment {
                plane: 1,
                prop: Prop::FbId,
                value: u64::from(fb),
            },
            // Cursor and dumb-buffer IDs are not owned by Imports.
            Assignment {
                plane: 2,
                prop: Prop::FbId,
                value: 10_000,
            },
            Assignment {
                plane: 3,
                prop: Prop::FbId,
                value: 10_001,
            },
        ]
    };
    scanout.imports.queue(&request(framebuffers[0]));
    scanout.imports.flip(device);
    scanout.request = request(framebuffers[1]).into();
    scanout.imports.queue(&scanout.request);
    framebuffers
}

fn complete(
    held: &mut Vec<Retired<Rc<u8>>>,
    crtc: u32,
    result: io::Result<()>,
    device: &mut FakeDevice,
    removed: &mut Vec<(u8, u32)>,
) {
    modeset(held, crtc, &result, |card, fb| {
        removed.push((**card, fb));
        device.remove_fb(fb);
    });
}

#[stilra_unit::test]
fn replacement_retires_only_owned_framebuffers_after_a_successful_modeset() {
    let (display, state, _client) = crate::backend::kms::cursor_state();
    let client = state.surfaces[1].obj.client().unwrap();
    let mut device: FakeDevice = "default".parse().unwrap();
    let (mut scanout, mut expected) = crate::scanout::composed::tests::target_history(&mut device);
    expected.extend(imported(
        &mut scanout,
        &mut device,
        &display.handle(),
        &client,
    ));
    let card = Rc::new(1);
    let owner = Rc::downgrade(&card);
    let mut held = Vec::new();
    let mut removed = Vec::new();
    hold(&mut held, card, scanout);
    assert!(
        owner.upgrade().is_some(),
        "the source descriptor stays owned"
    );

    complete(
        &mut held,
        7,
        Err(io::Error::other("modeset rejected")),
        &mut device,
        &mut removed,
    );
    assert!(removed.is_empty());
    complete(&mut held, 8, Ok(()), &mut device, &mut removed);
    assert!(
        removed.is_empty(),
        "another CRTC does not retire this output"
    );
    assert!(owner.upgrade().is_some());

    complete(&mut held, 7, Ok(()), &mut device, &mut removed);
    assert!(held.is_empty());
    assert!(owner.upgrade().is_none());
    expected.sort_unstable();
    removed.sort_unstable();
    assert_eq!(
        removed,
        expected.iter().map(|&fb| (1, fb)).collect::<Vec<_>>()
    );
    complete(&mut held, 7, Ok(()), &mut device, &mut removed);
    assert_eq!(
        removed.len(),
        expected.len(),
        "retire each owned ID exactly once"
    );
}

#[stilra_unit::test]
fn consecutive_replacements_and_rejected_commits_preserve_every_retirement() {
    let mut device: FakeDevice = "default".parse().unwrap();
    let card = Rc::new(2);
    let owner = Rc::downgrade(&card);
    let mut held = Vec::new();
    let mut expected = Vec::new();
    let mut removed = Vec::new();
    for _ in 0..2 {
        let (scanout, framebuffers) = crate::scanout::composed::tests::target_history(&mut device);
        expected.extend(framebuffers);
        hold(&mut held, card.clone(), scanout);
        complete(
            &mut held,
            7,
            Err(io::Error::other("replacement rejected")),
            &mut device,
            &mut removed,
        );
        assert!(removed.is_empty());
    }
    drop(card);
    assert_eq!(held.len(), 2);
    assert!(owner.upgrade().is_some());
    // A prepared replacement owns no scanout device on its first draw.
    // Retirement requires only the blocking modeset result and its source owner.
    complete(&mut held, 7, Ok(()), &mut device, &mut removed);
    expected.sort_unstable();
    removed.sort_unstable();
    assert_eq!(
        removed,
        expected.into_iter().map(|fb| (2, fb)).collect::<Vec<_>>()
    );
    assert!(owner.upgrade().is_none());
}

#[stilra_unit::test]
fn replaced_allocations_keep_their_owners_until_the_matching_modeset_succeeds() {
    struct Allocation {
        _fd: std::fs::File,
        id: u8,
        dropped: Rc<std::cell::RefCell<Vec<u8>>>,
    }
    impl Drop for Allocation {
        fn drop(&mut self) {
            self.dropped.borrow_mut().push(self.id);
        }
    }

    let dropped = Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut held = Vec::new();
    for id in 0..3 {
        hold_owned(
            &mut held,
            7,
            Allocation {
                _fd: stilra_sys::memory::anonymous_file().unwrap(),
                id,
                dropped: dropped.clone(),
            },
        );
        assert!(
            dropped.borrow().is_empty(),
            "the old allocation may still be scanned out"
        );
        owned_modeset(&mut held, 7, &Err(io::Error::other("modeset rejected")));
        assert!(dropped.borrow().is_empty());
    }
    owned_modeset(&mut held, 8, &Ok(()));
    assert!(
        dropped.borrow().is_empty(),
        "a different output cannot retire these allocations"
    );
    owned_modeset(&mut held, 7, &Ok(()));
    assert_eq!(*dropped.borrow(), [0, 1, 2]);
    assert!(held.is_empty());
    owned_modeset(&mut held, 7, &Ok(()));
    assert_eq!(
        *dropped.borrow(),
        [0, 1, 2],
        "no duplicate RAII destruction"
    );
}

#[stilra_unit::test]
fn vt_pause_clear_held_removes_all_imported_and_gpu_framebuffers() {
    let (display, state, _client) = crate::backend::kms::cursor_state();
    let client = state.surfaces[1].obj.client().unwrap();
    let mut device: FakeDevice = "default".parse().unwrap();
    let (mut scanout, mut expected) = crate::scanout::composed::tests::target_history(&mut device);
    expected.extend(imported(
        &mut scanout,
        &mut device,
        &display.handle(),
        &client,
    ));
    let mut held = Vec::new();
    hold(&mut held, Rc::new(1), scanout);

    let mut removed = Vec::new();
    clear_held(&mut held, |card, fb| {
        removed.push((**card, fb));
        device.remove_fb(fb);
    });

    assert!(held.is_empty());
    expected.sort_unstable();
    removed.sort_unstable();
    assert_eq!(
        removed,
        expected.iter().map(|&fb| (1, fb)).collect::<Vec<_>>()
    );
}
