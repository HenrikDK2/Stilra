//! linux-dmabuf feedback: the advertised table, its SCANOUT tranche and the surface objects.

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsFd;
use wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1 as feedback;
use wayland_server::protocol::wl_surface;
use wm_buffer::dmabuf::Format;
use wm_gpu::options::device_number;

pub type Accounts = std::collections::HashMap<
    wayland_server::backend::ClientId,
    std::sync::Weak<std::sync::atomic::AtomicUsize>,
>;

pub struct Feedback {
    pub accounts: std::sync::Mutex<Accounts>,
    pub formats: Vec<Format>,
    table: File,
    pub device: Vec<u8>,
}

impl Feedback {
    /// The sealed format table of `formats`, offered for the render device.
    pub fn with_formats(formats: Vec<Format>) -> io::Result<Self> {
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

    pub fn send(&self, obj: feedback::ZwpLinuxDmabufFeedbackV1) {
        self.send_with(obj, None);
    }

    /// The general tranche, after a SCANOUT tranche of table `indices` aimed at
    /// device `target` when given.
    pub fn send_with(&self, obj: feedback::ZwpLinuxDmabufFeedbackV1, scanout: Option<Tranche>) {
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

pub type Shared = std::sync::Arc<Feedback>;

/// Planned frames a candidacy must hold before the tranche is sent or withdrawn
/// (the debounce of wlroots' scene, `DMABUF_FEEDBACK_DEBOUNCE_FRAMES`).
pub const DEBOUNCE_FRAMES: u32 = 30;

/// A SCANOUT tranche: table `indices` for the display's device `target`.
pub struct Tranche<'a> {
    pub indices: &'a [u16],
    pub target: &'a [u8],
}

impl Tranche<'_> {
    pub fn send(&self, obj: &feedback::ZwpLinuxDmabufFeedbackV1) {
        obj.tranche_target_device(self.target.to_vec());
        obj.tranche_flags(feedback::TrancheFlags::Scanout);
        obj.tranche_formats(
            self.indices
                .iter()
                .copied()
                .flat_map(u16::to_ne_bytes)
                .collect(),
        );
        obj.tranche_done();
    }
}

/// One surface feedback object and what it was last told.
pub struct Watch {
    pub obj: feedback::ZwpLinuxDmabufFeedbackV1,
    pub surface: wl_surface::WlSurface,
    pub surface_id: Option<u32>,
    pub debounce: Debounce,
}

/// Candidate table indices of the latest frame, how many frames in a row they held, and
/// what the client holds (empty: the general tranche alone).
#[derive(Default)]
pub struct Debounce {
    seen: Vec<u16>,
    stable: u32,
    pub sent: Vec<u16>,
}

impl Watch {
    #[must_use]
    pub fn new(
        obj: feedback::ZwpLinuxDmabufFeedbackV1,
        surface: wl_surface::WlSurface,
        surface_id: Option<u32>,
    ) -> Self {
        Self {
            obj,
            surface,
            surface_id,
            debounce: Debounce::default(),
        }
    }

    /// The client got the plain table again.
    pub fn reset(&mut self) {
        self.debounce = Debounce::default();
    }
}

impl Debounce {
    /// Notes one frame's candidate `indices`; returns them once they differ from what
    /// the client holds and have held for [`DEBOUNCE_FRAMES`] frames.
    pub fn observe(&mut self, indices: Vec<u16>) -> Option<&[u16]> {
        if indices == self.seen {
            self.stable = self.stable.saturating_add(1);
        } else {
            self.seen = indices;
            self.stable = 0;
        }

        (self.stable >= DEBOUNCE_FRAMES && self.seen != self.sent).then(|| {
            self.sent.clone_from(&self.seen);
            self.sent.as_slice()
        })
    }
}

#[cfg(test)]
mod tests;
