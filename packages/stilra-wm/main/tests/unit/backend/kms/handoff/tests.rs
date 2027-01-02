use std::cell::{Cell, RefCell};
use std::io;
use stilra_login::greeter::Ending;
use stilra_sys_display::drm::XR30;
use wm::testing::internals::backend::kms::handoff::neutral::{Device, Fill};
use wm::testing::internals::backend::kms::handoff::{
    GpuFrame, copies, eligible, gpu_eligible, transfer,
};
use wm_kms::plan::FORMAT;
use wm_kms_api::phase::Phase;
use wm_scanout_model::buffer::Image;

#[stilra_unit::test]
fn only_a_presented_active_plan_can_transfer() {
    assert!(eligible(Phase::Active, true, false));
    assert!(!eligible(Phase::Active, false, false));
    assert!(!eligible(Phase::Active, true, true));
    assert!(!eligible(Phase::Paused, true, false));
    assert!(!eligible(Phase::Draining, true, false));
}

#[stilra_unit::test]
fn failed_steps_stop_before_transferring_the_restore_obligation() {
    let order = ["prepare", "commit", "close", "confirm"];
    for fail in 0..=order.len() {
        let calls = RefCell::new(Vec::new());
        let step = |at: usize| {
            calls.borrow_mut().push(order[at]);
            if at == fail {
                Err(io::Error::other(order[at]))
            } else {
                Ok(())
            }
        };
        let result = transfer(
            || step(0).map(|()| "owner"),
            || {
                step(1)?;
                Ok(("neutral", true))
            },
            |frame| {
                assert_eq!(frame, "neutral");
                step(2).map(|()| 42)
            },
            |owner, id, content| {
                assert_eq!((owner, id, content), ("owner", 42, true));
                step(3)
            },
        );
        assert_eq!(result.is_ok(), fail == order.len());
        assert_eq!(calls.into_inner(), order[..(fail + 1).min(order.len())]);
    }
}

/// Records every frame the handoff writes; `None` stands for black.
#[derive(Default)]
struct Recording {
    size: (usize, usize),
    pitch: usize,
    fail_create: bool,
    frames: Vec<Option<(u32, Vec<u8>)>>,
}

impl Device for Recording {
    type Frame = usize;

    fn size(&self) -> (usize, usize) {
        self.size
    }

    fn create(&mut self, format: u32, fill: Fill<'_>) -> wm_kms::plan::Result<usize> {
        // A fresh mapping starts dirty: everything must be written.
        let mut bytes = vec![0xa5; self.pitch * self.size.1 + 13];
        if self.fail_create || !fill(&mut bytes, self.pitch) {
            return Err("unwritten".into());
        }
        self.frames.push(Some((format, bytes)));
        Ok(self.frames.len() - 1)
    }

    fn black(&mut self) -> wm_kms::plan::Result<usize> {
        self.frames.push(None);
        Ok(self.frames.len() - 1)
    }
}

const W: usize = 3;
const H: usize = 130;
const SOURCE_PITCH: usize = 16;

fn source() -> Vec<u8> {
    (0..SOURCE_PITCH * H).map(|i| (i % 251) as u8 + 1).collect()
}

fn image(bytes: &[u8], format: u32) -> Image<'_> {
    Image {
        format,
        width: W,
        height: H,
        pitch: SOURCE_PITCH,
        bytes,
    }
}

fn device() -> Recording {
    Recording {
        size: (W, H),
        pitch: 20,
        ..Default::default()
    }
}

#[stilra_unit::test]
fn the_copy_matches_the_shown_bytes_and_writes_everything_else_black() {
    let bytes = source();
    for format in [FORMAT, XR30] {
        let mut device = device();
        let (id, content) = wm::testing::internals::backend::kms::handoff::neutral::frame(
            &mut device,
            Some(image(&bytes, format)),
            || 0,
        )
        .unwrap();
        assert!(content);
        let (made, copy) = device.frames[id].clone().unwrap();
        assert_eq!(made, format, "the copy keeps the source format");
        for y in 0..H {
            let row = &copy[y * 20..][..20];
            assert_eq!(&row[..W * 4], &bytes[y * SOURCE_PITCH..][..W * 4]);
            assert!(row[W * 4..].iter().all(|b| *b == 0), "padding cleared");
        }
        assert!(copy[20 * H..].iter().all(|b| *b == 0), "tail cleared");
    }
}

/// Spoils one property of the device or the shown image.
type Spoil = Box<dyn for<'a> Fn(&mut Recording, &mut Image<'a>)>;

#[stilra_unit::test]
fn any_doubt_hands_off_black() {
    let bytes = source();
    // A stale dma-buf frame, a client scanout or the timeout exit offer no source.
    let mut empty = device();
    let (id, content) =
        wm::testing::internals::backend::kms::handoff::neutral::frame(&mut empty, None, || 0)
            .unwrap();
    assert_eq!((empty.frames[id].is_none(), content), (true, false));

    let cases: [(&str, Spoil); 6] = [
        (
            "format",
            Box::new(|_, i| i.format = u32::from_le_bytes(*b"AR24")),
        ),
        ("width", Box::new(|d, _| d.size.0 = W + 1)),
        ("height", Box::new(|d, _| d.size.1 = H - 1)),
        ("pitch", Box::new(|_, i| i.pitch = W * 4 - 1)),
        (
            "short",
            Box::new(|_, i| i.bytes = &i.bytes[..i.bytes.len() - 5]),
        ),
        ("mapping", Box::new(|d, _| d.fail_create = true)),
    ];
    for (name, change) in cases {
        let mut device = device();
        let mut source = image(&bytes, FORMAT);
        change(&mut device, &mut source);
        let (id, content) = wm::testing::internals::backend::kms::handoff::neutral::frame(
            &mut device,
            Some(source),
            || 0,
        )
        .unwrap();
        assert!(!content, "{name}");
        assert_eq!(device.frames.len(), 1, "{name}");
        assert!(device.frames[id].is_none(), "{name}");
    }
}

#[stilra_unit::test]
fn a_copy_over_budget_hands_off_black() {
    let bytes = source();
    let mut device = device();
    let clock = Cell::new(0);
    let now = || {
        let t = clock.get();
        clock.set(t + wm::testing::internals::backend::kms::handoff::neutral::BUDGET_NS / 2);
        t
    };
    let (id, content) = wm::testing::internals::backend::kms::handoff::neutral::frame(
        &mut device,
        Some(image(&bytes, FORMAT)),
        now,
    )
    .unwrap();
    assert!(!content);
    assert!(device.frames[id].is_none());
}

#[stilra_unit::test]
fn only_the_presented_ending_may_copy() {
    assert!(copies(Ending::Shown));
    assert!(!copies(Ending::TimedOut));
}

#[stilra_unit::test]
fn gpu_readback_only_runs_for_clean_gpu_scanout_frames() {
    assert!(gpu_eligible(true, false, false, false));
    assert!(!gpu_eligible(false, false, false, false));
    assert!(!gpu_eligible(true, true, false, false));
    assert!(!gpu_eligible(true, false, true, false));
    assert!(!gpu_eligible(true, false, false, true));
}

#[stilra_unit::test]
fn gpu_dump_produces_matching_neutral_frame_for_hdr_sdr_and_xr30() {
    let packed: Vec<u8> = (0..W * H * 4).map(|i| (i % 251) as u8 + 1).collect();

    let hdr = GpuFrame::from_dump((W, H), Some(XR30), FORMAT, |is_hdr| {
        assert!(is_hdr);
        Ok(Some(packed.clone()))
    })
    .expect("HDR dump");
    let mut dev = device();
    let (id, content) = wm::testing::internals::backend::kms::handoff::neutral::frame(
        &mut dev,
        Some(hdr.image()),
        || 0,
    )
    .unwrap();
    assert!(content);
    assert_eq!(dev.frames[id].as_ref().unwrap().0, XR30);

    let sdr = GpuFrame::from_dump((W, H), None, FORMAT, |is_hdr| {
        assert!(!is_hdr);
        Ok(Some(packed.clone()))
    })
    .expect("SDR dump");
    let mut dev = device();
    let (id, content) = wm::testing::internals::backend::kms::handoff::neutral::frame(
        &mut dev,
        Some(sdr.image()),
        || 0,
    )
    .unwrap();
    assert!(content);
    assert_eq!(dev.frames[id].as_ref().unwrap().0, FORMAT);

    let xr30_sdr = GpuFrame::from_dump((1, 1), None, XR30, |is_hdr| {
        assert!(!is_hdr);
        Ok(Some(vec![0x00, 0x80, 0xff, 0xff]))
    })
    .expect("XR30 SDR dump");
    assert_eq!(xr30_sdr.format, XR30);
    let word = u32::from_le_bytes(xr30_sdr.bytes[..4].try_into().unwrap());
    assert_eq!((word >> 20) & 0x3ff, 0x3ff);
    assert_eq!((word >> 10) & 0x3ff, 0x202);
    assert_eq!(word & 0x3ff, 0);

    assert!(GpuFrame::from_dump((W, H), Some(XR30), FORMAT, |_| Ok(None)).is_none());
    assert!(GpuFrame::from_dump((W, H), None, FORMAT, |_| Err(io::Error::other("lost"))).is_none());
}
