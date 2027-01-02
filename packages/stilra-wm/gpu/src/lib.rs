//! The Vulkan renderer below `wm`: the device and canvas, per-surface upload
//! damage, the frame fence, staging trim, capture and dumb-buffer readback,
//! renderer selection and opening, device-loss recovery mechanics, and the
//! GPU profiler jobs. No `wm` types and no `State`: the root drives it with
//! plain data and narrow context structs ([`capture::CaptureTargets`]), and
//! keeps scene assembly from its surfaces (`wm::render::gpu`).

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
#![forbid(unsafe_code)]

pub mod capture;
pub mod coalesce;
pub mod dumb;
mod early;
pub mod lost;
mod memory;
pub mod options;
pub mod profile_jobs;
pub mod profile_probe;
pub mod shm_import;
pub mod staging;

pub use options::Selection;

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use stilra_sys_vulkan_api::vk::{Area, RenderCanvas, RenderDevice};
use wm_core_api::{damage::Damage, layout::Rect};

/// Poll token of the frame fence; the other renderer tokens count up from it.
pub const COMPLETE: u64 = 1 << 60;

/// The renderer proper. The root owns it inside its own renderer next to the
/// scene caches it paints with, and drives every frame.
pub struct Renderer<C> {
    pub canvas: C,
    /// Upload damage per surface id and the image size it was recorded at.
    pub damage: HashMap<u32, ((i32, i32), Damage)>,
    /// Fence of the frame in flight.
    pub pending: Option<OwnedFd>,
    pub capture: capture::Readback,
    pub staging: staging::StagingIdle,
    /// The last frame scanned out a client buffer directly; Vulkan composed nothing.
    pub direct: bool,
    pub completed_callbacks: bool,
    /// Scratch list of merged damage rects, reused across frames.
    pub merged: Vec<Rect>,
    /// How shm commits reach textures, decided once for this device.
    pub shm_import: shm_import::ShmImport,
    pub profile_fence: Option<stilra_trace::profile::Span>,
    pub profile_frame: Option<u64>,
    pub profile_job: Option<profile_jobs::Job>,
    pub profile_heap_sample: Option<u64>,
    pub profile_deep: Option<profile_jobs::Deep>,
    pub profile_probe: Option<std::path::PathBuf>,
    /// Readback of frames into the mirror (dumb buffers).
    pub mirror: dumb::Mirroring,
}

impl<C: RenderCanvas> Renderer<C> {
    pub fn new(canvas: C) -> Self {
        let shm_import = shm_import::ShmImport::probe(&canvas);

        Self {
            canvas,
            damage: HashMap::new(),
            pending: None,
            capture: capture::Readback::default(),
            staging: staging::StagingIdle::default(),
            direct: true,
            completed_callbacks: false,
            merged: Vec::new(),
            shm_import,
            profile_fence: None,
            profile_frame: None,
            profile_job: None,
            profile_heap_sample: None,
            // `STILRA_PROFILE_GPU=1` is redundant now (every recording is deep) but still accepted.
            profile_deep: (std::env::var("STILRA_PROFILE_GPU").as_deref() == Ok("1"))
                .then_some(profile_jobs::Deep),
            profile_probe: None,
            mirror: dumb::Mirroring::default(),
        }
    }

    /// Deep GPU evidence: `STILRA_PROFILE_GPU=1` or the recording's run-time switch.
    pub fn profile_deep(&self) -> bool {
        self.profile_deep.is_some() || profile_jobs::runtime()
    }

    /// The renderer's Vulkan device, shared with the dma-buf copier.
    pub fn device(&self) -> &std::rc::Rc<C::Device> {
        self.canvas.device()
    }

    /// Composes on lavapipe (Vulkan on the CPU), not a GPU.
    pub fn lavapipe(&self) -> bool {
        let name = self.device().name().to_ascii_lowercase();

        name.contains("llvmpipe") || name.contains("lavapipe")
    }

    /// `udmabuf-buffer`, or `copy (<reason>)` when shm commits copy on the CPU.
    pub fn shm_import_report(&self) -> String {
        self.shm_import.report()
    }

    /// Adds `damage` of surface `id`, whose image is `size`, to its next upload.
    pub fn upload_damage(&mut self, id: u32, size: (i32, i32), damage: &Damage) {
        if damage.is_empty() {
            return;
        }

        let entry = self
            .damage
            .entry(id)
            .or_insert_with(|| (size, Damage::new(size.0, size.1)));
        if entry.0 != size {
            *entry = (size, Damage::new(size.0, size.1));
        }

        for r in damage.iter() {
            entry.1.add(r);
        }
    }
}

/// `rect` as a Vulkan area.
#[inline]
pub fn area(rect: Rect) -> Area {
    Area {
        x: rect.x,
        y: rect.y,
        width: rect.w as u32,
        height: rect.h as u32,
    }
}

/// Whether `rect` covers any pixel.
#[inline]
pub fn visible(rect: Rect) -> bool {
    rect.w > 0 && rect.h > 0
}
