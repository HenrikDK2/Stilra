//! Default and surface linux-dmabuf v4 feedback fixture.
use super::{Client, Result, manager};
use std::{
    collections::HashSet,
    fs::File,
    os::unix::fs::{FileExt, MetadataExt},
    sync::atomic::{AtomicU16, Ordering},
};

use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_feedback_v1 as feedback;

pub(super) fn exercise(
    client: &mut Client,
    manager: &manager::ZwpLinuxDmabufV1,
    queue: &mut EventQueue<Client>,
) -> Result<()> {
    let queue_handle = queue.handle();
    let default = manager.get_default_feedback(&queue_handle, AtomicU16::default());
    let surface =
        manager.get_surface_feedback(&client.surface, &queue_handle, AtomicU16::default());
    queue.roundtrip(client)?;
    default.destroy();
    surface.destroy();

    Ok(())
}

impl Dispatch<feedback::ZwpLinuxDmabufFeedbackV1, AtomicU16> for Client {
    fn event(
        _: &mut Self,
        _: &feedback::ZwpLinuxDmabufFeedbackV1,
        event: feedback::Event,
        entries: &AtomicU16,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let device = std::fs::metadata("/dev/dri/renderD128")
            .map(|m| m.rdev())
            .unwrap_or_default()
            .to_ne_bytes();
        match event {
            feedback::Event::FormatTable { fd, size } => {
                assert_eq!(size % 16, 0);
                let count = u16::try_from(size / 16).unwrap();
                entries.store(count, Ordering::Relaxed);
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
                assert_eq!(d, device);
                eprintln!("main");
            }
            feedback::Event::TrancheTargetDevice { device: d } => {
                assert_eq!(d, device);
                eprintln!("target");
            }
            feedback::Event::TrancheFormats { indices } => {
                assert_eq!(
                    indices,
                    (0..entries.load(Ordering::Relaxed))
                        .flat_map(u16::to_ne_bytes)
                        .collect::<Vec<_>>()
                );
                eprintln!("formats");
            }
            feedback::Event::TrancheDone => eprintln!("tranche"),
            feedback::Event::Done => eprintln!("done"),
            _ => {}
        }
    }
}
