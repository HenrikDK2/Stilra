//! Direct scanout of client dma-bufs on KMS planes.
//!
//! Each frame turns the planner's [`Plan`] into plane assignments: client buffers are
//! imported as framebuffers (cached per `wl_buffer`), each carries its acquire fence as
//! `IN_FENCE_FD`, and a changed configuration is validated with TEST_ONLY. A refused
//! (plane, format, modifier) is never planned again and the frame falls back to
//! composition. Headless runs use the same code with [`FakeDevice`] (`--kms-fake`) and
//! trace every request that would be committed.
pub(crate) mod caps;
mod composed;
pub(crate) mod device;
mod import;
pub(crate) mod request;
mod retry;
mod session;
pub(in crate::backend::kms) use session::apply;
pub(crate) mod setup;

mod fake_cursor;

use crate::{
    render::planes::{CursorPath, Format, MAX_OVERLAYS, PlaneModel, Primary, Slot},
    state::State,
    trace::Event,
};

use caps::KmsPlane;
pub(crate) use device::{CardDevice, Device, FakeDevice};
use request::{Assignment, Shown};
use std::os::fd::OwnedFd;
use wayland_server::Resource;
use wm_core::layout::Rect;

/// Primary, overlays and cursor.
const MAX_PLANES: usize = 2 + MAX_OVERLAYS;

/// What TEST_ONLY validated for one plane. Framebuffer ids change every client frame;
/// a new buffer of the same layout needs no new test.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    plane: u32,
    format: Format,
    source: Rect,
    destination: Rect,
}

type Keys = [Option<Key>; MAX_PLANES];

/// The compositor's cursor sprite framebuffer and where it is shown.
#[derive(Clone, Copy)]
pub(crate) struct CursorImage {
    pub fb: u32,
    pub rect: Rect,
}

pub(crate) struct Scanout {
    pub(crate) planes: Vec<KmsPlane>,
    crtc: u32,
    imports: import::Imports,
    request: Vec<Assignment>,
    keys: Keys,
    tested: Option<Keys>,
    /// Sync files referenced by `request`; open until the request is committed.
    fences: Vec<OwnedFd>,
    traced: Vec<Assignment>,
    fake: Option<FakeDevice>,
    /// GPU scanout targets and this frame's image; see `composed.rs`.
    pub(crate) gpu: composed::Composed,
}

/// Overlay and cursor planes scan out dma-bufs only; the primary plane copies shm.
pub(crate) fn kms_like(model: &mut PlaneModel) {
    for caps in model.overlays.iter_mut().chain(model.cursor.as_mut()) {
        caps.shm = false;
    }
}

impl Scanout {
    /// Scanout on `planes` of `crtc`; `model` gives the primary formats GPU targets use.
    pub(crate) fn new(planes: Vec<KmsPlane>, crtc: u32, model: &PlaneModel) -> Box<Self> {
        Box::new(Self {
            planes,
            crtc,
            imports: import::Imports::default(),
            request: Vec::new(),
            keys: [None; MAX_PLANES],
            tested: None,
            fences: Vec::new(),
            traced: Vec::new(),
            fake: None,
            gpu: composed::Composed::new(model),
        })
    }

    /// Scanout against a fake device mirroring `model`'s planes.
    pub(crate) fn fake(mut device: FakeDevice, model: &PlaneModel) -> Box<Self> {
        let planes = device::fake_planes(model);
        device.set_planes(&planes);

        let mut scanout = Self::new(planes, 7, model);
        scanout.fake = Some(device);

        scanout
    }

    pub(crate) fn request(&self) -> &[Assignment] {
        &self.request
    }

    fn plane(&self, slot: Slot) -> Option<KmsPlane> {
        self.planes.iter().copied().find(|plane| plane.slot == slot)
    }

    /// The backend committed `request`: its framebuffers are queued for display.
    pub(crate) fn committed(&mut self) {
        self.imports.queue(&self.request);
        self.fences.clear();
        self.gpu.committed();
    }

    /// The queued request reached the screen; framebuffers it replaced may be freed.
    pub(crate) fn flipped(&mut self, device: &mut dyn Device) {
        self.imports.flip(device);
        self.gpu.flipped(device);
    }
}

/// A plane the plan could not use: the format to blacklist on it.
struct Refused(Slot, Format);

impl State {
    /// The cursor sprite of fake-device frames.
    fn fake_cursor(&self) -> CursorImage {
        // The plane buffer has the device's cursor size, whatever the image size.
        let side = self
            .planes
            .as_ref()
            .and_then(|planner| planner.cursor_buffer_size())
            .unwrap_or((64, 64));

        CursorImage {
            fb: 1000,
            rect: self.kms_cursor_rect(side),
        }
    }

    pub(super) fn kms_cursor_rect(&self, size: (i32, i32)) -> Rect {
        let hotspot = self.cursor.image().hotspot;
        Rect::new(
            self.hover.position.0 as i32 - hotspot.0 as i32,
            self.hover.position.1 as i32 - hotspot.1 as i32,
            size.0,
            size.1,
        )
    }

    /// Builds this frame's plane request on `device`.
    ///
    /// Returns the client framebuffer on the primary plane, or `None` when the backend
    /// shows its composed buffer there.
    pub(crate) fn scan_out(
        &mut self,
        device: &mut dyn Device,
        cursor: Option<CursorImage>,
    ) -> Option<u32> {
        let mut scanout = self.scanout.take()?;

        // Each refusal blacklists one (plane, format), so this ends within MAX_PLANES.
        let settled = retry::tested_within(MAX_PLANES + 1, || {
            match self.build_request(&mut scanout, device, cursor) {
                Ok(fb) => Some(fb),
                Err(Refused(slot, format)) => {
                    let fourcc = String::from_utf8_lossy(&format.fourcc);
                    let name = scanout.plane(slot).map_or_else(String::new, |p| p.name());
                    let text = format!("kms-reject {name} {fourcc}:{:#x}", format.modifier);
                    self.trace.push(Event::Text(text.into()));

                    if let Some(planner) = &mut self.planes {
                        planner.reject(slot, format);
                    }

                    scanout.gpu.refused(slot, format, &mut self.trace);

                    // The next frame composes the refused surface; its lease is imported then.
                    self.dirty.add(self.bounds());
                    self.plan_planes();
                    None
                }
            }
        });

        // Never commit an untested request: fall back to composite-only,
        // with no direct scanout and no cursor plane.
        let primary = settled.unwrap_or_else(|| {
            self.planes = None;
            self.build_request(&mut scanout, device, None)
                .ok()
                .flatten()
        });

        // A GPU frame traces its request once the render fence is attached.
        if !scanout.gpu.awaits_fence(primary.is_some()) {
            scanout.trace_request(&mut self.trace, primary.is_some());
        }

        super::frame_trace::direct(self, primary);

        self.scanout = Some(scanout);
        primary
    }

    /// Fake-device frame for headless runs: build, commit and flip at once.
    pub(crate) fn scan_out_fake(&mut self) {
        let Some(mut device) = self
            .scanout
            .as_mut()
            .and_then(|scanout| scanout.fake.take())
        else {
            return;
        };

        self.scan_out(&mut device, Some(self.fake_cursor()));

        let scanout = self.scanout.as_mut().expect("scanout survives a frame");
        scanout.committed();
        scanout.flipped(&mut device);
        scanout.fake = Some(device);
    }

    fn build_request(
        &mut self,
        scanout: &mut Scanout,
        device: &mut dyn Device,
        cursor: Option<CursorImage>,
    ) -> Result<Option<u32>, Refused> {
        scanout.request.clear();
        scanout.fences.clear();
        scanout.keys = [None; MAX_PLANES];

        let plan = self.planes.as_ref().and_then(|planner| planner.current());
        // Captures read the composed frame, so they keep every surface composed.
        let plan = plan.filter(|_| !self.capture.blocks_direct());

        let mut primary_fb = None;

        if let Some(plane) = scanout.plane(Slot::Primary) {
            let shown = match plan.map(|plan| plan.primary) {
                Some(Primary::Scanout(id)) => self.show(scanout, device, &plane, id)?,
                _ => None,
            };

            if let Some(shown) = &shown {
                primary_fb = Some(shown.fb);
                request::push_plane(&mut scanout.request, &plane, scanout.crtc, Some(shown));
            } else {
                scanout.push_composed(&plane);
            }
        }

        for index in 0..MAX_OVERLAYS as u8 {
            let Some(plane) = scanout.plane(Slot::Overlay(index)) else {
                break;
            };

            let surface = plan.and_then(|plan| {
                plan.overlays
                    .iter()
                    .flatten()
                    .find(|overlay| overlay.plane == index)
                    .map(|overlay| overlay.surface)
            });

            let shown = match surface {
                Some(id) => self.show(scanout, device, &plane, id)?,
                None => None,
            };

            request::push_plane(&mut scanout.request, &plane, scanout.crtc, shown.as_ref());
        }

        if let Some(plane) = scanout.plane(Slot::Cursor) {
            let on_plane = plan.is_none_or(|plan| plan.cursor == CursorPath::Plane);
            let shown = cursor.filter(|_| on_plane).map(|cursor| Shown {
                fb: cursor.fb,
                source: Rect::new(0, 0, cursor.rect.w, cursor.rect.h),
                destination: cursor.rect,
                fence: None,
            });

            request::push_plane(&mut scanout.request, &plane, scanout.crtc, shown.as_ref());
        }

        if scanout.tested != Some(scanout.keys) {
            self.trace
                .push(Event::Number("kms-test", scanout.request.len() as u64));

            if super::frame_trace::test_planes(device, &scanout.request, self.seq).is_err() {
                return Err(request::profile_refusal(scanout, self.seq));
            }

            scanout.tested = Some(scanout.keys);
        }

        Ok(primary_fb)
    }

    /// What `plane` shows for surface `id`: its current dma-buf, imported, with the
    /// acquire fence. `None` for shm buffers, which only the primary plane shows (copied
    /// by the backend).
    fn show(
        &self,
        scanout: &mut Scanout,
        device: &mut dyn Device,
        plane: &KmsPlane,
        id: u32,
    ) -> Result<Option<Shown>, Refused> {
        use std::os::fd::AsRawFd;

        let Some(layer) = self.planes.as_ref().and_then(|planner| planner.layer(id)) else {
            return Ok(None);
        };

        let destination = layer.rect;
        let format = layer.format;

        let Some(surface) = self.surfaces.iter().find(|surface| surface.id == id) else {
            return Ok(None);
        };

        let Some(buffer) = surface.dma.current.as_ref().filter(|_| layer.dmabuf) else {
            return Ok(None);
        };

        let Some(image) = buffer.data::<crate::handlers::linux_dmabuf::Image>() else {
            return Ok(None);
        };

        let fb = scanout
            .imports
            .fb(device, buffer, image)
            .map_err(|_| Refused(plane.slot, format))?;

        let origin = surface.buffer_rect();
        let source = Rect::new(
            destination.x - origin.x,
            destination.y - origin.y,
            destination.w,
            destination.h,
        );

        let fence = import::acquire_fence(image, surface.shown_acquire());

        let fence_fd = fence.as_ref().map(AsRawFd::as_raw_fd);
        scanout.fences.extend(fence);

        scanout.keys[key_index(plane.slot)] = Some(Key {
            plane: plane.id,
            format,
            source,
            destination,
        });

        Ok(Some(Shown {
            fb,
            source,
            destination,
            fence: fence_fd,
        }))
    }
}

fn key_index(slot: Slot) -> usize {
    match slot {
        Slot::Primary => 0,
        Slot::Overlay(index) => 1 + usize::from(index),
        Slot::Cursor => MAX_PLANES - 1,
    }
}

impl Scanout {
    /// The plane to blame for a refused request: the lowest overlay first, then the
    /// primary plane; a game on the primary plane outranks windows on overlays.
    fn culprit(&self) -> Refused {
        let blamed = self
            .keys
            .iter()
            .flatten()
            .filter_map(|key| {
                let plane = self.planes.iter().find(|plane| plane.id == key.plane)?;
                Some((plane.slot, key.format))
            })
            .max_by_key(|(slot, _)| match slot {
                Slot::Overlay(index) => 2 + u16::from(*index),
                Slot::Primary => 1,
                Slot::Cursor => 0,
            });

        let (slot, format) = blamed.unwrap_or((Slot::Cursor, Format::linear(b"AR24")));

        Refused(slot, format)
    }
}
