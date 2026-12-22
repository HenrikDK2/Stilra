//! Direct scanout of client dma-bufs on KMS planes.
//!
//! Each frame turns the planner's [`Plan`] into plane assignments: client buffers are
//! imported as framebuffers (cached per `wl_buffer`), each carries its acquire fence as
//! `IN_FENCE_FD`, and a changed configuration is validated with TEST_ONLY. A refused
//! (plane, format, modifier) is never planned again and the frame falls back to
//! composition. Headless runs use the same code with [`FakeDevice`] (`--kms-fake`) and
//! trace every request that would be committed.
pub(crate) use wm_kms::scanout::{caps, device, request};
mod composed;
pub(super) mod dumb_idle;
mod import;
mod refusal;
mod retirement;
pub(super) mod session;
mod show;
pub(crate) use retirement::Retirement;
pub(in crate::backend::kms) use session::apply;
use wm_kms::scanout::retry;

mod fake_cursor;

use crate::{
    render::planes::{CursorPath, Format, MAX_OVERLAYS, PlaneModel, Primary, Slot},
    state::State,
    trace::Event,
};

use caps::KmsPlane;
pub(crate) use device::{CardDevice, Device, FakeDevice, FbSource};
use request::{Assignment, Shown};
use std::os::fd::OwnedFd;
use wm_core::layout::Rect;

/// Primary, overlays and cursor.
const MAX_PLANES: usize = 2 + MAX_OVERLAYS;

/// What TEST_ONLY validated for one plane. Framebuffer ids change every client frame;
/// a new buffer of the same layout needs no new test.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    plane: u32,
    surface: Option<u32>,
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
    is_fake: bool,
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
            is_fake: false,
            gpu: composed::Composed::new(model),
        })
    }

    /// Scanout against a fake device mirroring `model`'s planes.
    pub(crate) fn fake(mut device: FakeDevice, model: &PlaneModel) -> Box<Self> {
        let planes = device::fake_planes(model);
        device.set_planes(&planes);

        let mut scanout = Self::new(planes, 7, model);
        scanout.fake = Some(device);
        scanout.is_fake = true;

        scanout
    }

    pub(crate) fn request(&self) -> &[Assignment] {
        &self.request
    }

    fn plane(&self, slot: Slot) -> Option<KmsPlane> {
        self.planes.iter().copied().find(|plane| plane.slot == slot)
    }

    /// Drops any staged plane assignments and fences, forcing re-validation on next scanout.
    pub(in crate::backend::kms) fn clear_request(&mut self) {
        self.request.clear();
        self.fences.clear();
        self.tested = None;
    }

    /// The backend committed `request`: its framebuffers are queued for display.
    pub(crate) fn committed(&mut self) {
        self.imports.queue(&self.request);
        if !self.is_fake {
            self.request.clear();
        }
        self.fences.clear();
        self.gpu.committed();
    }

    /// The queued request reached the screen; framebuffers it replaced may be freed.
    pub(crate) fn flipped(&mut self, device: &mut dyn Device) {
        self.imports.flip(device);
        self.gpu.flipped(device);
    }
}

/// A plane the plan could not use: blamed slot, optional client surface, and format.
struct Refused(Slot, Option<u32>, Format);

impl State {
    /// The cursor sprite of fake-device frames.
    fn fake_cursor(&self) -> CursorImage {
        // The plane buffer has the device's cursor size, whatever the image size.
        let side = self
            .direct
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
        let hotspot = self.pointer.cursor.image().hotspot;
        Rect::new(
            self.pointer.hover.position.0 as i32 - hotspot.0 as i32,
            self.pointer.hover.position.1 as i32 - hotspot.1 as i32,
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
        let mut scanout = self.direct.scanout.take()?;

        if let (Some(planner), Some(c)) = (&mut self.direct.planes, cursor) {
            planner.sync_cursor_refusal(self.pointer.cursor.generation(), c.rect);
        }

        let mut cursor_allowed = cursor;

        // Each refusal scopes out one surface, cursor state, or GPU target, ending within MAX_PLANES.
        let settled = retry::tested_within(MAX_PLANES + 1, || {
            match self.build_request(&mut scanout, device, cursor_allowed) {
                Ok(fb) => Some(fb),
                Err(Refused(slot, surface, format)) => {
                    let fourcc = String::from_utf8_lossy(&format.fourcc);
                    let name = scanout.plane(slot).map_or_else(String::new, |p| p.name());
                    let text = format!("kms-reject {name} {fourcc}:{:#x}", format.modifier);
                    self.trace.push(Event::Text(text.into()));

                    if slot == Slot::Cursor {
                        cursor_allowed = None;
                        if let (Some(planner), Some(c)) = (&mut self.direct.planes, cursor) {
                            planner.refuse_cursor(self.pointer.cursor.generation(), c.rect);
                        }
                    } else if let Some(surface_id) = surface {
                        if let Some(planner) = &mut self.direct.planes {
                            planner.reject_surface(slot, surface_id, format);
                        }
                    } else {
                        scanout.gpu.refused(slot, format, &mut self.trace);
                    }

                    // The next frame composes the refused surface; its lease is imported then.
                    self.dirty.add(self.drawn_area());
                    self.plan_planes();
                    None
                }
            }
        });

        // Never commit an untested request: fall back to composite-only for this frame,
        // clearing the saved plan so composition paints overlays and preserving `self.planes`.
        let primary = settled.unwrap_or_else(|| {
            let mut saved = self.direct.planes.take();
            let fb = match self.build_request(&mut scanout, device, None) {
                Ok(fb) => fb,
                Err(_) => {
                    scanout.clear_request();
                    None
                }
            };
            if let Some(planner) = &mut saved {
                planner.clear_current();
            }
            self.direct.planes = saved;
            fb
        });

        // A GPU frame traces its request once the render fence is attached.
        if !scanout.gpu.awaits_fence(primary.is_some()) {
            scanout.trace_request(&mut self.trace, primary.is_some());
        }

        super::frame_trace::direct(self, primary);

        self.direct.scanout = Some(scanout);
        primary
    }

    /// Fake-device frame for headless runs: build, commit and flip at once.
    pub(crate) fn scan_out_fake(&mut self) {
        let Some(mut device) = self
            .direct
            .scanout
            .as_mut()
            .and_then(|scanout| scanout.fake.take())
        else {
            return;
        };

        self.scan_out(&mut device, Some(self.fake_cursor()));

        let scanout = self
            .direct
            .scanout
            .as_mut()
            .expect("scanout survives a frame");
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

        let plan = self
            .direct
            .planes
            .as_ref()
            .and_then(|planner| planner.current());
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

            if let Some(shown) = &shown {
                // Omit on-screen `(x, y)` so 1px cursor moves do not trigger TEST_ONLY,
                // while keeping size and edge-clipping distinct and Slot::Cursor in keys.
                let bounds = self.on_monitor(self.drawn_area());
                let clipped = shown.destination.clip(bounds) != shown.destination;
                let destination = if clipped {
                    shown.destination
                } else {
                    Rect::new(0, 0, shown.destination.w, shown.destination.h)
                };
                scanout.keys[key_index(Slot::Cursor)] = Some(Key {
                    plane: plane.id,
                    surface: None,
                    format: Format::linear(b"AR24"),
                    source: shown.source,
                    destination,
                });
            }

            request::push_plane(&mut scanout.request, &plane, scanout.crtc, shown.as_ref());
        }

        if scanout.tested != Some(scanout.keys) {
            self.trace
                .push(Event::Number("kms-test", scanout.request.len() as u64));

            if super::frame_trace::test_planes(device, &scanout.request, self.clock.seq).is_err() {
                return Err(refusal::profile_refusal(scanout, self.clock.seq));
            }

            scanout.tested = Some(scanout.keys);
        }

        Ok(primary_fb)
    }
}

fn key_index(slot: Slot) -> usize {
    match slot {
        Slot::Primary => 0,
        Slot::Overlay(index) => 1 + usize::from(index),
        Slot::Cursor => MAX_PLANES - 1,
    }
}
