//! The plane request of one display: its assignments, what TEST_ONLY validated and the
//! fences it references.
use crate::{composed::Composed, imports::Imports};
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use wm_core_api::layout::Rect;
use wm_kms_scanout::{
    planes::{Format, MAX_OVERLAYS, PlaneModel, Slot},
    scanout::{
        caps::KmsPlane,
        device::{self, Device, FakeDevice},
        request::{self, Assignment, CursorImage, Prop, Shown},
    },
};
use wm_trace_model::{Event, Trace};

/// Primary, overlays and cursor.
pub const MAX_PLANES: usize = 2 + MAX_OVERLAYS;

/// What TEST_ONLY validated for one plane. Framebuffer ids change every client frame;
/// a new buffer of the same layout needs no new test.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub plane: u32,
    pub surface: Option<u32>,
    pub format: Format,
    pub source: Rect,
    pub destination: Rect,
}

pub type Keys = [Option<Key>; MAX_PLANES];

pub struct Scanout {
    pub planes: Vec<KmsPlane>,
    pub crtc: u32,
    pub imports: Imports,
    pub request: Vec<Assignment>,
    pub keys: Keys,
    pub tested: Option<Keys>,
    /// Sync files referenced by `request`; open until the request is committed.
    pub fences: Vec<OwnedFd>,
    pub traced: Vec<Assignment>,
    pub fake: Option<FakeDevice>,
    pub is_fake: bool,
    pub cursor_dropped: bool,
    pub repair_leases: bool,
    /// GPU scanout targets and this frame's image; see `composed.rs`.
    pub gpu: Composed,
}

/// Overlay and cursor planes scan out dma-bufs only; the primary plane copies shm.
pub fn kms_like(model: &mut PlaneModel) {
    for caps in model.overlays.iter_mut().chain(model.cursor.as_mut()) {
        caps.shm = false;
    }
}

impl Scanout {
    /// Notes a request that detached the cursor offered to its plane.
    pub fn note_cursor_request(&mut self, cursor: Option<CursorImage>) {
        self.cursor_dropped = cursor.is_some_and(|cursor| {
            self.plane(Slot::Cursor).is_some_and(|plane| {
                !self.request.iter().any(|assignment| {
                    assignment.plane == plane.id
                        && assignment.prop == Prop::FbId
                        && assignment.value == u64::from(cursor.fb)
                })
            })
        });
    }

    /// Scanout on `planes` of `crtc`; `model` gives the primary formats GPU targets use.
    pub fn new(planes: Vec<KmsPlane>, crtc: u32, model: &PlaneModel) -> Box<Self> {
        Box::new(Self {
            planes,
            crtc,
            imports: Imports::default(),
            request: Vec::new(),
            keys: [None; MAX_PLANES],
            tested: None,
            fences: Vec::new(),
            traced: Vec::new(),
            fake: None,
            is_fake: false,
            cursor_dropped: false,
            repair_leases: false,
            gpu: Composed::new(model),
        })
    }

    /// Scanout against a fake device mirroring `model`'s planes.
    pub fn fake(mut device: FakeDevice, model: &PlaneModel) -> Box<Self> {
        let planes = device::fake_planes(model);
        device.set_planes(&planes);

        let mut scanout = Self::new(planes, 7, model);
        scanout.fake = Some(device);
        scanout.is_fake = true;

        scanout
    }

    pub fn request(&self) -> &[Assignment] {
        &self.request
    }

    pub fn plane(&self, slot: Slot) -> Option<KmsPlane> {
        self.planes.iter().copied().find(|plane| plane.slot == slot)
    }

    /// Drops any staged plane assignments and fences, forcing re-validation on next scanout.
    pub fn clear_request(&mut self) {
        self.request.clear();
        self.fences.clear();
        self.tested = None;
        self.cursor_dropped = false;
        self.repair_leases = false;
    }

    /// The backend committed `request`: its framebuffers are queued for display.
    pub fn committed(&mut self) {
        self.imports.queue(&self.request);
        if !self.is_fake {
            self.request.clear();
        }
        self.fences.clear();
        self.gpu.committed();
    }

    /// The queued request reached the screen; framebuffers it replaced may be freed.
    pub fn flipped(&mut self, device: &mut (impl Device + ?Sized)) {
        self.imports.flip(device);
        self.gpu.flipped(device);
    }
}

impl Scanout {
    /// The primary plane while composing: this frame's GPU image (fence attached after
    /// the render is submitted), or only a cleared fence over the dumb buffer.
    pub fn push_composed(&mut self, plane: &KmsPlane) {
        let Some((targets, index)) = self.gpu.targets.as_ref().zip(self.gpu.frame) else {
            for prop in [Prop::SrcX, Prop::SrcY] {
                self.request.push(Assignment {
                    plane: plane.id,
                    prop,
                    value: 0,
                });
            }

            request::push_fence(&mut self.request, plane, None);
            return;
        };

        let shown = Shown {
            fb: targets.fb(index),
            source: targets.size,
            destination: targets.size,
            fence: None,
        };

        request::push_plane(&mut self.request, plane, self.crtc, Some(&shown));

        self.keys[key_index(plane.slot)] = Some(Key {
            plane: plane.id,
            surface: None,
            format: targets.format(index),
            source: targets.size,
            destination: targets.size,
        });
    }

    /// Points the primary plane's `IN_FENCE_FD` at a duplicate of `fence`, kept open
    /// until the request is committed.
    pub fn attach_fence(&mut self, fence: BorrowedFd<'_>) -> std::io::Result<()> {
        let Some(primary) = self.plane(Slot::Primary) else {
            return Ok(());
        };

        let fence = fence.try_clone_to_owned()?;
        let value = fence.as_raw_fd() as u64;

        let assignment = self.request.iter_mut().find(|assignment| {
            assignment.plane == primary.id && assignment.prop == Prop::InFenceFd
        });

        if let Some(Assignment { value: slot, .. }) = assignment {
            *slot = value;
            self.fences.push(fence);
        }

        Ok(())
    }

    /// Traces the request when it differs from the last traced one.
    pub fn trace_request(&mut self, trace: &mut Trace, client: bool) {
        if self.request == self.traced || !trace.enabled() {
            return;
        }

        let source = match (client, self.gpu.frame) {
            (true, _) => "client",
            (false, Some(_)) => "gpu",
            (false, None) => "composed",
        };

        let planes = request::describe(&self.request, &self.planes);
        trace.push(Event::Text(format!("kms primary={source}{planes}").into()));
        self.traced.clone_from(&self.request);
    }
}

pub fn key_index(slot: Slot) -> usize {
    match slot {
        Slot::Primary => 0,
        Slot::Overlay(index) => 1 + usize::from(index),
        Slot::Cursor => MAX_PLANES - 1,
    }
}
