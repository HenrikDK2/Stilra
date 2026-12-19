use crate::handlers::*;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsFd;
use wayland_protocols::wp::linux_dmabuf::zv1::server::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_feedback_v1 as feedback,
    zwp_linux_dmabuf_v1 as manager,
};

#[path = "linux_dmabuf_commit.rs"]
mod commit;
#[path = "linux_dmabuf_copier.rs"]
pub(crate) mod copier;
#[path = "linux_dmabuf_fence.rs"]
pub(crate) mod fence;
#[path = "linux_dmabuf_half.rs"]
mod half;
#[path = "linux_dmabuf_held.rs"]
pub(crate) mod held;
#[path = "linux_dmabuf_import.rs"]
mod import;
#[path = "linux_dmabuf_lease.rs"]
mod lease;
#[path = "linux_dmabuf_params.rs"]
mod parameters;
#[path = "linux_dmabuf_scanout.rs"]
pub(crate) mod scanout;
#[path = "linux_dmabuf_yuv.rs"]
pub(crate) mod yuv;
pub(crate) use parameters::{Image, is_half_float};

const FORMATS: &[([u8; 4], u64, u32)] = &[
    (*b"XR24", 0, 1),
    (*b"AR24", 0, 1),
    (*b"XB24", 0, 1),
    (*b"AB24", 0, 1),
    (*b"XR30", 0, 1),
    (*b"AR30", 0, 1),
    (*b"XB30", 0, 1),
    (*b"AB30", 0, 1),
    // Y'CbCr: decoded on the CPU from system-memory dma-bufs (`yuv`).
    (*b"NV12", 0, 2),
    (*b"P010", 0, 2),
    (*b"YUYV", 0, 1),
    (*b"YU12", 0, 3),
];
/// Half-float RGB (scRGB when undescribed), offered only while the Vulkan
/// renderer composes (`Copier::open`): it samples them in place and no CPU
/// reader reads their eight-byte pixels, so the feedback withdraws them with
/// that renderer.
const HALF_FLOAT: &[([u8; 4], u64, u32)] = &[(*b"XB4H", 0, 1), (*b"AB4H", 0, 1)];
type Accounts = std::collections::HashMap<
    wayland_server::backend::ClientId,
    std::sync::Weak<std::sync::atomic::AtomicUsize>,
>;
struct Feedback {
    accounts: std::sync::Mutex<Accounts>,
    formats: Vec<([u8; 4], u64, u32)>,
    table: File,
    device: Vec<u8>,
}

impl Feedback {
    fn with_formats(formats: Vec<([u8; 4], u64, u32)>) -> io::Result<Self> {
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

pub(crate) use wm_gpu::options::device_number;

pub(in crate::handlers) fn register(d: &DisplayHandle) -> io::Result<()> {
    let data = Feedback::with_formats(FORMATS.to_vec())?;
    d.create_global::<State, manager::ZwpLinuxDmabufV1, _>(4, std::sync::Arc::new(data));

    Ok(())
}

type Shared = std::sync::Arc<Feedback>;
impl GlobalDispatch<manager::ZwpLinuxDmabufV1, Shared> for State {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        new: New<manager::ZwpLinuxDmabufV1>,
        data: &Shared,
        init: &mut DataInit<'_, Self>,
    ) {
        state
            .render
            .copier
            .linear
            .get_or_insert_with(|| data.clone());
        let mut accounts = data.accounts.lock().unwrap();
        accounts.retain(|_, a| a.strong_count() > 0);
        let entry = accounts.entry(client.id()).or_default();
        let account = entry.upgrade().unwrap_or_default();
        *entry = std::sync::Arc::downgrade(&account);
        let obj = init.init(new, (data.clone(), account));

        for &(format, modifier, _) in FORMATS {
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
    |s, manager, req, data, init| {
        match req {
            manager::Request::CreateParams { params_id } => {
                s.render.copier.prepare(s.render.gpu.as_ref());
                init.init(params_id, parameters::Planes::new(data.1.clone()));
            }
            manager::Request::GetDefaultFeedback { id } => {
                let obj = init.init(id, ());
                if !s.can_add_dmabuf_feedback(&obj) {
                    manager.post_error(0u32, "too many dmabuf feedback objects");
                    return;
                }
                // Mesa allocates its EGL swapchain from the initial feedback.
                s.render.copier.prepare(s.render.gpu.as_ref());
                s.render.copier.initial_feedback(obj.clone(), &data.0);
                s.render.copier.listeners.push(obj);
            }
            manager::Request::GetSurfaceFeedback { id, surface } => {
                let obj = init.init(id, ());
                if !s.can_add_dmabuf_feedback(&obj) {
                    manager.post_error(0u32, "too many dmabuf feedback objects");
                    return;
                }
                s.render.copier.prepare(s.render.gpu.as_ref());
                s.render.copier.initial_feedback(obj.clone(), &data.0);
                s.watch_surface_feedback(obj, surface);
            }
            _ => {}
        }
    }
);
impl Dispatch<feedback::ZwpLinuxDmabufFeedbackV1, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &feedback::ZwpLinuxDmabufFeedbackV1,
        _: feedback::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        obj: &feedback::ZwpLinuxDmabufFeedbackV1,
        _: &(),
    ) {
        state.render.copier.listeners.retain(|item| item != obj);
        state
            .render
            .copier
            .watches
            .retain(|watch| &watch.obj != obj);
    }
}

#[derive(Default)]
pub(crate) struct Release {
    next: Vec<wl_buffer::WlBuffer>,
    submitted: Vec<wl_buffer::WlBuffer>,
    /// Shm buffers a frame copies on the GPU; dropping one releases it.
    next_shm: Vec<crate::render::direct::DirectPresent>,
    submitted_shm: Vec<crate::render::direct::DirectPresent>,
    orphans: Vec<(stilra_sys_vulkan::vk::external::Copy, wl_buffer::WlBuffer)>,
    pub(crate) syncobj: super::linux_drm_syncobj::Releases,
    /// Scratch for `held::Snapshot`; cleared at the start of every release pass.
    holds_scratch: Vec<wayland_server::backend::ObjectId>,
}

impl Release {
    fn reap_copies(&mut self) {
        let mut i = 0;

        while i < self.orphans.len() {
            if matches!(
                stilra_sys_dmabuf::dmabuf::sync_file_ready(self.orphans[i].0.completion()),
                Ok(false)
            ) {
                i += 1;
            } else {
                let (_, buffer) = self.orphans.swap_remove(i);
                self.retire(Some(buffer));
            }
        }
    }

    pub(crate) fn pending(&self) -> bool {
        !self.next.is_empty() || !self.next_shm.is_empty()
    }

    /// Keeps a shm buffer held until the frame that copies from its pages completes.
    pub(crate) fn retire_shm(&mut self, buffer: crate::render::direct::DirectPresent) {
        self.next_shm.push(buffer);
    }

    pub(crate) fn retire(&mut self, b: Option<wl_buffer::WlBuffer>) {
        if let Some(b) = b
            && (b.is_alive() || self.syncobj.has_buffer(&b))
            && !self.next.contains(&b)
        {
            self.next.push(b)
        }
    }

    /// Whether a frame or a copy may still read `buffer` before it is released.
    pub(crate) fn holds(&self, buffer: &wl_buffer::WlBuffer) -> bool {
        self.next.contains(buffer)
            || self.submitted.contains(buffer)
            || self.orphans.iter().any(|(_, orphan)| orphan == buffer)
    }

    pub(crate) fn submit(&mut self) {
        if self.submitted.is_empty() {
            std::mem::swap(&mut self.next, &mut self.submitted);
        } else {
            let mut seen: std::collections::HashSet<_> =
                self.submitted.iter().map(Resource::id).collect();
            for buffer in self.next.drain(..) {
                if seen.insert(buffer.id()) {
                    self.submitted.push(buffer);
                }
            }
        }

        if self.submitted_shm.is_empty() {
            std::mem::swap(&mut self.next_shm, &mut self.submitted_shm);
        } else {
            self.submitted_shm.append(&mut self.next_shm);
        }
    }
}

impl State {
    pub(crate) fn finish_dma_release(&mut self) {
        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("dma-release-holds-once") {
            stilra_sys::opt_active!("dma-release-holds-once");
            return self.finish_dma_release_once();
        }

        self.finish_dma_release_old();
    }

    fn finish_dma_release_old(&mut self) {
        let mut held = held::SurfaceHolds::new(&self.surfaces);

        for b in self.dma_release.submitted.drain(..) {
            if b.is_alive()
                && !held.holds(&b)
                // perf-ok: small bounded `orphans`; linear scan beats building an index
                && !self
                    // perf-ok: small bounded `orphans`; linear scan beats building an index
                    .dma_release
                    // perf-ok: small bounded `orphans`; linear scan beats building an index
                    .orphans
                    .iter()
                    .any(|(_, buffer)| buffer == &b)
                // perf-ok: small bounded `next`; linear scan beats building an index
                && !self.dma_release.next.contains(&b)
            {
                b.release()
            }
        }

        self.dma_release.submitted_shm.clear();
        self.signal_release_points();
    }

    /// `finish_dma_release` with one surface snapshot shared by the buffer and syncobj
    /// passes. Nothing mutates the surfaces or release state between its build and last query.
    fn finish_dma_release_once(&mut self) {
        let mut scratch = std::mem::take(&mut self.dma_release.holds_scratch);
        let mut held = held::Snapshot::new(&self.surfaces, &mut scratch);

        for b in self.dma_release.submitted.drain(..) {
            if b.is_alive()
                && !held::Held::holds(&mut held, &b)
                // perf-ok: small bounded `orphans`; linear scan beats building an index
                && !self.dma_release.orphans.iter().any(|(_, buffer)| buffer == &b)
                // perf-ok: small bounded `next`; linear scan beats building an index
                && !self.dma_release.next.contains(&b)
            {
                b.release()
            }
        }

        self.dma_release.submitted_shm.clear();
        self.dma_release.signal_points(&mut held);
        self.dma_release.holds_scratch = scratch;
    }
}

/// Queues a commit on `surface` that attaches `buffer`, so the surface holds it.
#[cfg(feature = "testing")]
pub(crate) fn queue_held(surface: &mut crate::state::Surface, buffer: &wl_buffer::WlBuffer) {
    let mut commit = commit::Commit::snapshot(surface, None, None, false, false);
    commit.buffer = crate::handlers::staged::Update::Set(buffer.clone());
    surface.dma.queue.push_back(commit);
}
