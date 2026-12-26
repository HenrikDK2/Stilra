//! Default and surface linux-dmabuf v4 feedback fixture.
use super::{Client, Result, manager};
use std::{collections::HashSet, fs::File, os::unix::fs::FileExt, sync::Mutex};

use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_feedback_v1 as feedback;

pub(super) fn exercise(
    client: &mut Client,
    manager: &manager::ZwpLinuxDmabufV1,
    queue: &mut EventQueue<Client>,
) -> Result<()> {
    let queue_handle = queue.handle();
    let device = super::device_number()?.to_ne_bytes();
    let state = |surface| {
        Mutex::new(Report {
            device,
            surface,
            ..Default::default()
        })
    };
    let default = manager.get_default_feedback(&queue_handle, state(false));
    let surface = manager.get_surface_feedback(&client.surface, &queue_handle, state(true));
    for object in [&default, &surface] {
        let report = object
            .data::<Mutex<Report>>()
            .ok_or("missing feedback state")?;
        while !report.lock().unwrap().done {
            queue.blocking_dispatch(client)?;
        }
    }

    default.destroy();
    surface.destroy();

    Ok(())
}

#[derive(Default)]
struct Report {
    device: [u8; 8],
    surface: bool,
    entries: u16,
    target: Option<Vec<u8>>,
    flags: Option<feedback::TrancheFlags>,
    indices: Vec<u16>,
    general: bool,
    done: bool,
    main: Option<Vec<u8>>,
}

impl Report {
    fn valid_tranche(&self) -> bool {
        let Some(target) = self.target.as_ref() else {
            return false;
        };
        if self.general || self.indices.is_empty() || target.len() != self.device.len() {
            return false;
        }

        match self.flags {
            Some(flags) if flags.is_empty() => {
                target == &self.device && self.indices.iter().copied().eq(0..self.entries)
            }
            Some(flags) if flags == feedback::TrancheFlags::Scanout => {
                self.surface && self.indices.iter().all(|index| *index < self.entries)
            }
            _ => false,
        }
    }
}

impl Dispatch<feedback::ZwpLinuxDmabufFeedbackV1, Mutex<Report>> for Client {
    fn event(
        _: &mut Self,
        _: &feedback::ZwpLinuxDmabufFeedbackV1,
        event: feedback::Event,
        state: &Mutex<Report>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut report = state.lock().unwrap();
        match event {
            feedback::Event::FormatTable { fd, size } => {
                assert_eq!(size % 16, 0);
                let count = u16::try_from(size / 16).unwrap();
                report.entries = count;
                report.general = false;
                report.done = false;
                report.main = None;
                let mut bytes = vec![0; size as usize];
                File::from(fd).read_exact_at(&mut bytes, 0).unwrap();
                let pairs: HashSet<_> = bytes
                    .as_chunks::<16>()
                    .0
                    .iter()
                    .map(|entry| {
                        (
                            u32::from_ne_bytes(entry[..4].try_into().unwrap()),
                            u64::from_ne_bytes(entry[8..].try_into().unwrap()),
                        )
                    })
                    .collect();
                assert_eq!(pairs.len(), usize::from(count));

                for format in [
                    b"XR24", b"AR24", b"XR30", b"AR30", b"NV12", b"P010", b"YUYV", b"YU12",
                ] {
                    assert!(pairs.contains(&(u32::from_le_bytes(*format), 0)));
                }

                eprintln!("table");
            }
            feedback::Event::MainDevice { device: d } => {
                assert_eq!(d, report.device);
                report.main = Some(d);
                eprintln!("main");
            }
            feedback::Event::TrancheTargetDevice { device } => {
                report.target = Some(device);
                eprintln!("target");
            }
            feedback::Event::TrancheFlags { flags } => {
                let wayland_client::WEnum::Value(flags) = flags else {
                    panic!("unknown tranche flags")
                };

                report.flags = Some(flags);
            }
            feedback::Event::TrancheFormats { indices } => {
                let (chunks, tail) = indices.as_chunks::<2>();
                assert!(tail.is_empty());
                report
                    .indices
                    .extend(chunks.iter().copied().map(u16::from_ne_bytes));
                eprintln!("formats");
            }
            feedback::Event::TrancheDone => {
                assert!(report.valid_tranche(), "invalid feedback tranche");
                report.general = report.flags.take().unwrap().is_empty();
                report.target = None;
                report.indices.clear();
                eprintln!("tranche");
            }
            feedback::Event::Done => {
                assert!(report.general && report.main.is_some());
                report.done = true;
                eprintln!("done");
            }
            _ => {}
        }
    }
}

#[test]
fn scanout_has_its_own_target_and_a_subset_of_formats() {
    let mut report = Report {
        entries: 2,
        device: [1; 8],
        target: Some(vec![2; 8]),
        flags: Some(feedback::TrancheFlags::Scanout),
        indices: vec![1],
        ..Default::default()
    };
    assert!(!report.valid_tranche());
    report.surface = true;
    assert!(report.valid_tranche());
    report.indices = vec![2];
    assert!(!report.valid_tranche());
    report.indices = vec![0, 1];
    report.flags = Some(feedback::TrancheFlags::empty());
    assert!(!report.valid_tranche());
    report.target = Some(vec![1; 8]);
    assert!(report.valid_tranche());
}
