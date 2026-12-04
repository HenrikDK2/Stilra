use super::*;
use std::fs::File;
use std::io::{self, Write};
use std::os::{fd::AsFd, unix::fs::MetadataExt};
use wayland_protocols::wp::linux_dmabuf::zv1::server::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_feedback_v1 as feedback,
    zwp_linux_dmabuf_v1 as manager,
};

#[path = "linux_dmabuf_fence.rs"]
pub(crate) mod fence;
#[path = "linux_dmabuf_import.rs"]
mod import;
#[path = "linux_dmabuf_params.rs"]
mod parameters;
pub(crate) use parameters::Image;

const FORMATS: &[([u8; 4], u64)] = &[(*b"XR24", 0), (*b"AR24", 0), (*b"XR30", 0), (*b"AR30", 0)];
type Accounts = std::collections::HashMap<
    wayland_server::backend::ClientId,
    std::sync::Weak<std::sync::atomic::AtomicUsize>,
>;
struct Feedback {
    accounts: std::sync::Mutex<Accounts>,
    table: File,
    device: Vec<u8>,
}
impl Feedback {
    fn new() -> io::Result<Self> {
        let mut table = wm_sys::memory::anonymous_file()?;
        for &(format, modifier) in FORMATS {
            table.write_all(&u32::from_le_bytes(format).to_ne_bytes())?;
            table.write_all(&[0; 4])?;
            table.write_all(&modifier.to_ne_bytes())?;
        }
        wm_sys::memory::seal(&table)?;
        let dev = match std::fs::metadata("/dev/dri/renderD128") {
            Ok(meta) => meta.rdev(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e),
        };
        Ok(Self {
            accounts: Default::default(),
            table,
            device: dev.to_ne_bytes().to_vec(),
        })
    }
    fn send(&self, obj: feedback::ZwpLinuxDmabufFeedbackV1) {
        obj.format_table(self.table.as_fd(), (FORMATS.len() * 16) as u32);
        obj.main_device(self.device.clone());
        obj.tranche_target_device(self.device.clone());
        obj.tranche_flags(feedback::TrancheFlags::empty());
        obj.tranche_formats(
            (0..FORMATS.len() as u16)
                .flat_map(u16::to_ne_bytes)
                .collect(),
        );
        obj.tranche_done();
        obj.done();
    }
}
pub(super) fn register(d: &DisplayHandle) -> io::Result<()> {
    let data = Feedback::new()?;
    d.create_global::<State, manager::ZwpLinuxDmabufV1, _>(4, std::sync::Arc::new(data));
    Ok(())
}
type Shared = std::sync::Arc<Feedback>;
impl GlobalDispatch<manager::ZwpLinuxDmabufV1, Shared> for State {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        new: New<manager::ZwpLinuxDmabufV1>,
        data: &Shared,
        init: &mut DataInit<'_, Self>,
    ) {
        let mut accounts = data.accounts.lock().unwrap();
        accounts.retain(|_, a| a.strong_count() > 0);
        let entry = accounts.entry(client.id()).or_default();
        let account = entry.upgrade().unwrap_or_default();
        *entry = std::sync::Arc::downgrade(&account);
        let obj = init.init(new, (data.clone(), account));
        for &(format, modifier) in FORMATS {
            let fmt = u32::from_le_bytes(format);
            match obj.version() {
                1 | 2 => obj.format(fmt),
                3 => obj.modifier(fmt, (modifier >> 32) as u32, modifier as u32),
                _ => {}
            }
        }
    }
}
requests!(
    manager::ZwpLinuxDmabufV1,
    (Shared, parameters::Account),
    |_s, _obj, req, data, init| {
        match req {
            manager::Request::CreateParams { params_id } => {
                init.init(params_id, parameters::Planes::new(data.1.clone()));
            }
            manager::Request::GetDefaultFeedback { id }
            | manager::Request::GetSurfaceFeedback { id, .. } => data.0.send(init.init(id, ())),
            _ => {}
        }
    }
);
requests!(feedback::ZwpLinuxDmabufFeedbackV1);

#[derive(Default)]
pub(crate) struct Release {
    next: Vec<wl_buffer::WlBuffer>,
    submitted: Vec<wl_buffer::WlBuffer>,
}
impl Release {
    pub(crate) fn pending(&self) -> bool {
        !self.next.is_empty()
    }
    pub(crate) fn retire(&mut self, b: Option<wl_buffer::WlBuffer>) {
        if let Some(b) = b
            && b.is_alive()
            && !self.next.contains(&b)
        {
            self.next.push(b)
        }
    }
    pub(crate) fn submit(&mut self) {
        std::mem::swap(&mut self.next, &mut self.submitted)
    }
}
impl State {
    pub(crate) fn finish_dma_release(&mut self) {
        for b in self.dma_release.submitted.drain(..) {
            if b.is_alive()
                && !self.surfaces.iter().any(|s| s.dma.holds(&b))
                && !self.dma_release.next.contains(&b)
            {
                b.release()
            }
        }
    }
}
