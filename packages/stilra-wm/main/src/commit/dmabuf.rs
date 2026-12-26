//! Client dma-bufs: which formats are offered, and commits waiting for their buffer's fence.

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsFd;
use wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1 as feedback;
use wm_buffer::dmabuf::{FORMATS, Format, HALF_FLOAT, Image};
use wm_gpu::options::device_number;

mod commit;
pub(crate) mod copier;
pub(crate) mod fence;
mod half;
pub(crate) mod held;
mod import;
mod lease;
mod readback;
mod release;
pub(crate) mod scanout;
pub(crate) mod yuv;

pub(crate) use readback::Retry as ReadbackRetry;
pub(crate) use release::Release;

pub(crate) type Accounts = std::collections::HashMap<
    wayland_server::backend::ClientId,
    std::sync::Weak<std::sync::atomic::AtomicUsize>,
>;

pub(crate) struct Feedback {
    pub(crate) accounts: std::sync::Mutex<Accounts>,
    formats: Vec<Format>,
    table: File,
    device: Vec<u8>,
}

impl Feedback {
    pub(crate) fn with_formats(formats: Vec<Format>) -> io::Result<Self> {
        let mut table = stilra_sys::memory::anonymous_file()?;

        for &(format, modifier, _) in &formats {
            table.write_all(&u32::from_le_bytes(format).to_ne_bytes())?;
            table.write_all(&[0; 4])?;
            table.write_all(&modifier.to_ne_bytes())?;
        }

        stilra_sys::memory::seal(&table)?;
        let dev = device_number()?;

        Ok(Self {
            accounts: Default::default(),
            formats,
            table,
            device: dev.to_ne_bytes().to_vec(),
        })
    }

    fn send(&self, obj: feedback::ZwpLinuxDmabufFeedbackV1) {
        self.send_with(obj, None);
    }

    /// The general tranche, after a SCANOUT tranche of table `indices` aimed at
    /// device `target` when given.
    fn send_with(
        &self,
        obj: feedback::ZwpLinuxDmabufFeedbackV1,
        scanout: Option<scanout::Tranche>,
    ) {
        obj.format_table(self.table.as_fd(), (self.formats.len() * 16) as u32);
        obj.main_device(self.device.clone());

        if let Some(tranche) = scanout {
            tranche.send(&obj);
        }

        obj.tranche_target_device(self.device.clone());
        obj.tranche_flags(feedback::TrancheFlags::empty());
        obj.tranche_formats(
            (0..self.formats.len() as u16)
                .flat_map(u16::to_ne_bytes)
                .collect(),
        );
        obj.tranche_done();
        obj.done();
    }
}

pub(crate) type Shared = std::sync::Arc<Feedback>;

/// Queues a commit on `surface` that attaches `buffer`, so the surface holds it.
#[cfg(feature = "testing")]
pub(crate) fn queue_held(
    surface: &mut crate::state::Surface,
    buffer: &wayland_server::protocol::wl_buffer::WlBuffer,
) {
    let mut commit = commit::Commit::snapshot(surface, None, None, false, false);
    commit.buffer = wm_buffer::staged::Update::Set(buffer.clone());
    surface.dma.queue.push_back(commit);
}
