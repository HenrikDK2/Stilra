//! Renderer replacement reopens target negotiation without freeing displayed buffers.

use wm_compose::gpu_targets::GpuTargetState;
use wm_gpu_frame::kms::GpuKmsState;
pub(crate) mod fallback;

use std::io;
use stilra_sys_vulkan::vk::ScanoutImage;
use wm_core::layout::Rect;
use wm_gpu_frame::scanout::request::{Assignment, Prop, Shown};
use wm_gpu_frame::scanout::{Device, FakeDevice, FbSource, Scanout, device, request};
use wm_kms::gpu_target;
use wm_kms::gpu_target::GpuTargets;
use wm_kms::planes::{Format, PlaneModel, Slot};
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::State;

struct RecordingDevice {
    inner: FakeDevice,
    removed: Vec<u32>,
}

impl RecordingDevice {
    fn new() -> Self {
        Self {
            inner: "default".parse().unwrap(),
            removed: Vec::new(),
        }
    }
}

impl Device for RecordingDevice {
    fn add_fb(&mut self, image: &FbSource<'_>) -> io::Result<u32> {
        self.inner.add_fb(image)
    }

    fn add_target(&mut self, image: &ScanoutImage, fourcc: [u8; 4]) -> io::Result<u32> {
        self.inner.add_target(image, fourcc)
    }

    fn remove_fb(&mut self, fb: u32) {
        self.removed.push(fb);
        self.inner.remove_fb(fb);
    }

    fn test(&mut self, request: &[Assignment]) -> io::Result<()> {
        self.inner.test(request)
    }
}

fn with_targets(device: &mut dyn Device) -> Box<Scanout> {
    let model: PlaneModel = "default".parse().unwrap();
    let mut scanout = Scanout::new(device::fake_planes(&model), 7, &model);
    // The fake importer needs image metadata and owned descriptors, without Vulkan.
    let images: Vec<_> = (0..gpu_target::SWAPCHAIN)
        .map(|_| ScanoutImage {
            fd: stilra_sys::memory::anonymous_file().unwrap().into(),
            width: 64,
            height: 32,
            modifier: 0,
            planes: vec![(0, 64 * 4)],
        })
        .collect();
    let mut targets = GpuTargets::new(device, &images, *b"XR24").unwrap();
    scanout.gpu.frame = targets.acquire();
    scanout.gpu.targets = Some(targets);
    scanout
}

pub(crate) fn target_history(device: &mut dyn Device) -> (Box<Scanout>, Vec<u32>) {
    let mut scanout = with_targets(device);
    let mut framebuffers: Vec<_> = scanout.gpu.targets.as_ref().unwrap().fbs().collect();
    let first = scanout.gpu.frame.unwrap();
    scanout.gpu.targets.as_mut().unwrap().rendered(first);
    scanout.committed();
    scanout.flipped(device);
    let targets = scanout.gpu.targets.as_mut().unwrap();
    let next = targets.acquire().unwrap();
    targets.rendered(next);
    scanout.committed();
    scanout.gpu.drop_targets();

    let mut current = with_targets(device);
    let targets = current.gpu.targets.as_mut().unwrap();
    framebuffers.extend(targets.fbs());
    targets.rendered(current.gpu.frame.unwrap());
    scanout.gpu.targets = current.gpu.targets.take();
    scanout.gpu.frame = current.gpu.frame;
    (scanout, framebuffers)
}

#[stilra_unit::test]
fn renderer_boundary_clears_target_refusal_and_preserves_retired_framebuffers() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let mut device = RecordingDevice::new();
    let mut scanout = with_targets(&mut device);
    let framebuffers: Vec<_> = scanout.gpu.targets.as_ref().unwrap().fbs().collect();
    scanout
        .gpu
        .refused(Slot::Primary, Format::linear(b"XR24"), &mut state.trace);
    assert!(scanout.gpu.off);
    assert!(scanout.gpu.targets.is_none());
    assert!(scanout.gpu.frame.is_none());

    scanout.gpu.drop_targets();
    assert!(
        scanout.gpu.off,
        "an ordinary drop must retain the current renderer's refusal"
    );
    state.direct.scanout = Some(scanout);
    state.drop_gpu_targets();
    let scanout = state.direct.scanout.as_mut().unwrap();
    assert!(
        !scanout.gpu.off,
        "the next renderer must be allowed to negotiate targets"
    );
    assert_eq!(scanout.gpu.retired, framebuffers);
    assert!(device.removed.is_empty());

    scanout.flipped(&mut device);
    assert_eq!(device.removed, framebuffers);
    scanout.flipped(&mut device);
    assert_eq!(
        device.removed, framebuffers,
        "framebuffers retire exactly once"
    );
}

#[stilra_unit::test]
fn renderer_boundary_retires_displayed_and_queued_targets_only_after_flip() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let mut device = RecordingDevice::new();
    let mut scanout = with_targets(&mut device);
    let framebuffers: Vec<_> = scanout.gpu.targets.as_ref().unwrap().fbs().collect();

    let first = scanout.gpu.frame.unwrap();
    scanout.gpu.targets.as_mut().unwrap().rendered(first);
    scanout.committed();
    scanout.flipped(&mut device);
    let targets = scanout.gpu.targets.as_mut().unwrap();
    let next = targets.acquire().unwrap();
    assert_ne!(first, next);
    targets.rendered(next);
    scanout.committed();

    state.direct.scanout = Some(scanout);
    state.drop_gpu_targets();
    let scanout = state.direct.scanout.as_mut().unwrap();
    assert!(scanout.gpu.targets.is_none());
    assert!(scanout.gpu.frame.is_none());
    assert!(
        device.removed.is_empty(),
        "the previous request may still be displayed"
    );
    scanout.flipped(&mut device);
    assert_eq!(device.removed, framebuffers);
    scanout.flipped(&mut device);
    assert_eq!(device.removed, framebuffers);
}

fn image() -> ScanoutImage {
    ScanoutImage {
        fd: stilra_sys::memory::anonymous_file().unwrap().into(),
        width: 64,
        height: 32,
        modifier: 0,
        planes: vec![(0, 64 * 4)],
    }
}

#[stilra_unit::test]
fn double_buffer_holds_two_images_and_never_renders_into_the_shown_one() {
    let mut device = RecordingDevice::new();
    let images = [image(), image()];
    let mut targets = GpuTargets::new(&mut device, &images, *b"XR24").unwrap();
    let mut shown = None;

    for _ in 0..5000 {
        let index = targets
            .acquire()
            .expect("flip completes before the next frame");
        assert_ne!(Some(index), shown, "rendered into the scanned-out image");
        targets.rendered(index);
        targets.committed();
        targets.flipped();
        shown = Some(index);
        assert_eq!(targets.settle(|_| panic!("fixed depth")), None);
        assert_eq!(targets.count(), 2);
    }
}

#[stilra_unit::test]
fn third_image_grows_when_busy_and_is_freed_after_a_quiet_period() {
    let mut device = RecordingDevice::new();
    let images = [image(), image()];
    let mut targets = GpuTargets::new(&mut device, &images, *b"XR24").unwrap();

    // Frame 1 shown; frame 2 queued behind a flip that has not completed.
    for round in 0..2 {
        let index = targets.acquire().unwrap();
        targets.rendered(index);
        targets.committed();
        if round == 0 {
            targets.flipped();
        }
    }
    assert!(targets.acquire().is_none(), "both images busy");

    targets.grow(&mut device, &image(), *b"XR24").unwrap();
    assert_eq!(targets.count(), 3);
    assert_eq!(targets.acquire(), Some(2), "the grown image is free");

    let mut freed = None;
    for _ in 0..2000 {
        targets.flipped();
        freed = freed.or(targets.settle(|_| true));
        let index = targets.acquire().unwrap();
        targets.rendered(index);
        targets.committed();
    }
    assert!(freed.is_some(), "quiet period frees the third image");
    assert_eq!(targets.count(), 2);
}

#[stilra_unit::test]
fn adaptive_selection_reacquires_if_the_next_slot_is_retired() {
    let mut device = RecordingDevice::new();
    let mut scanout = with_targets(&mut device);
    let targets = scanout.gpu.targets.as_mut().unwrap();
    targets.rendered(1);
    targets.committed();
    let third = targets.fb(2);
    for _ in 0..1200 {
        assert_eq!(targets.settle(|_| panic!("flip pending")), None);
    }

    targets.flipped();

    for _ in 0..1199 {
        assert_eq!(
            scanout
                .gpu
                .acquire(true, |_| panic!("still in quiet period")),
            Some(2)
        );
    }

    assert_eq!(
        scanout.gpu.acquire(false, |_| panic!("fixed depth")),
        Some(2)
    );
    assert_eq!(scanout.gpu.acquire(true, |_| false), Some(2));
    assert_eq!(scanout.gpu.acquire(true, |index| index == 2), Some(0));
    assert_eq!(scanout.gpu.targets.as_ref().unwrap().count(), 2);
    assert_eq!(scanout.gpu.retired, [third]);
    assert!(device.removed.is_empty());
}

#[stilra_unit::test]
fn initial_allocates_two_images() {
    assert_eq!(gpu_target::initial(), 2);
}

#[stilra_unit::test]
fn hold_error_drops_gpu_target_and_returns_no_gpu_primary() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let mut device: FakeDevice = "default".parse().unwrap();
    let (scanout, _fbs) = target_history(&mut device);
    state.direct.scanout = Some(scanout);

    let (_client_primary, gpu_primary) = state.recover_hold_error(&mut device, None);

    assert!(
        !gpu_primary,
        "hold error must not report a valid GPU primary"
    );
    assert!(!state.has_gpu_target());
}
