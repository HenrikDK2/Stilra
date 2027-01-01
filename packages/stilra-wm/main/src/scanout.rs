//! Direct scanout of client dma-bufs on KMS planes.
//!
//! Each frame turns the planner's [`Plan`] into plane assignments: client buffers are
//! imported as framebuffers (cached per `wl_buffer`), each carries its acquire fence as
//! `IN_FENCE_FD`, and a changed configuration is validated with TEST_ONLY. A refused
//! (plane, format, modifier) is never planned again and the frame falls back to
//! composition. Headless runs use the same code with [`FakeDevice`] (`--kms-fake`) and
//! trace every request that would be committed.
use crate::render::direct::DirectState;
use crate::render::planes::scene::PlanesSceneState as _;
use crate::render::views::frame::ViewsFrameState as _;
use crate::scanout::fake_cursor::fake_cursor;
use crate::scanout::refusal::ScanoutRefusalState as _;
use crate::scanout::show::show;
pub(crate) use wm_kms::scanout::{caps, device, request};
pub(crate) mod composed;
mod import;
pub(crate) mod refusal;
mod show;
pub(crate) use wm_gpu_paint::trace;
use wm_kms::scanout::retry;
pub(crate) use wm_scanout_model::retirement::Retirement;
pub(crate) use wm_scanout_model::scanout::{Key, MAX_PLANES, Scanout, key_index, kms_like};

pub(crate) use wm_gpu_paint::fake_cursor;

use crate::render::planes::{CursorPath, Format, MAX_OVERLAYS, Primary, Slot};
use crate::state::State;
use crate::trace::Event;

use caps::KmsPlane;
#[cfg(feature = "unit-tests")]
pub(crate) use device::FakeDevice;
#[cfg(feature = "unit-tests")]
pub(crate) use device::FbSource;
pub(crate) use device::{CardDevice, Device};
use request::{CursorImage, Shown};
use wm_core::layout::Rect;

/// A plane the plan could not use: blamed slot, optional client surface, and format.
struct Refused(Slot, Option<u32>, Format);

/// Kms scanout behaviour of the compositor.
pub(crate) trait KmsScanoutState {
    /// Builds this frame's plane request on `device`.
    ///
    /// Returns the client framebuffer on the primary plane, or `None` when the backend
    /// shows its composed buffer there.
    fn scan_out(
        &mut self,
        device: &mut (impl Device + ?Sized),
        cursor: Option<CursorImage>,
    ) -> Option<u32>;
    /// Fake-device frame for headless runs: build, commit and flip at once.
    fn scan_out_fake(&mut self);
}

impl KmsScanoutState for State {
    fn scan_out(
        &mut self,
        device: &mut (impl Device + ?Sized),
        cursor: Option<CursorImage>,
    ) -> Option<u32> {
        let mut scanout = self.direct.scanout.take()?;

        if let (Some(planner), Some(c)) = (&mut self.direct.planes, cursor) {
            planner.sync_cursor_refusal(self.pointer.cursor.generation(), c.rect);
        }

        let mut cursor_allowed = cursor;
        let mut refused = false;

        // Each refusal scopes out one surface, cursor state, or GPU target, ending within MAX_PLANES.
        let settled = retry::tested_within(MAX_PLANES + 1, || {
            match build_request(self, &mut scanout, device, cursor_allowed) {
                Ok(fb) => Some(fb),
                Err(Refused(slot, surface, format)) => {
                    refused = true;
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
                    self.plan_planes(Self::color_reaches_output);
                    None
                }
            }
        });

        // Never commit an untested request: fall back to composite-only for this frame,
        // clearing the saved plan so composition paints overlays and preserving `self.planes`.
        let primary = settled.unwrap_or_else(|| {
            let mut saved = self.direct.planes.take();
            let fb = match build_request(self, &mut scanout, device, None) {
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

        scanout.repair_leases = refused;
        scanout.note_cursor_request(cursor);

        // A GPU frame traces its request once the render fence is attached.
        if !scanout.gpu.awaits_fence(primary.is_some()) {
            scanout.trace_request(&mut self.trace, primary.is_some());
        }

        trace::direct(self, primary);

        self.direct.scanout = Some(scanout);
        primary
    }

    fn scan_out_fake(&mut self) {
        let Some(mut device) = self
            .direct
            .scanout
            .as_mut()
            .and_then(|scanout| scanout.fake.take())
        else {
            return;
        };

        let client = self
            .scan_out(&mut device, Some(fake_cursor(self)))
            .is_some();
        self.repair_scanout_leases(client);

        let scanout = self
            .direct
            .scanout
            .as_mut()
            .expect("scanout survives a frame");
        scanout.committed();
        scanout.flipped(&mut device);
        scanout.fake = Some(device);
    }
}

fn build_request(
    state: &mut State,
    scanout: &mut Scanout,
    device: &mut (impl Device + ?Sized),
    cursor: Option<CursorImage>,
) -> Result<Option<u32>, Refused> {
    scanout.request.clear();
    scanout.fences.clear();
    scanout.keys = [None; MAX_PLANES];

    let plan = state
        .direct
        .planes
        .as_ref()
        .and_then(|planner| planner.current());
    // Captures read the composed frame, so they keep every surface composed.
    let plan = plan.filter(|_| !state.capture.blocks_direct());

    let mut primary_fb = None;

    if let Some(plane) = scanout.plane(Slot::Primary) {
        let shown = match plan.map(|plan| plan.primary) {
            Some(Primary::Scanout(id)) => show(state, scanout, device, &plane, id)?,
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
            Some(id) => show(state, scanout, device, &plane, id)?,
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
            let bounds = state.on_monitor(state.drawn_area());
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
        state
            .trace
            .push(Event::Number("kms-test", scanout.request.len() as u64));

        if trace::test_planes(device, &scanout.request, state.clock.seq).is_err() {
            return Err(refusal::profile_refusal(scanout, state.clock.seq));
        }

        scanout.tested = Some(scanout.keys);
    }

    Ok(primary_fb)
}
