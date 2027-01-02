//! Display resources built without changing the active session or compositor state.
use super::cursor::{
    CursorPlane, {self},
};
use super::head::Head;
use crate::State;
use crate::backend::kms::scanout::retirement::{retire_buffers, retire_scanout};
use crate::commit::dmabuf::release::DmabufReleaseStateOps as _;
use stilra_sys_display::drm;
use wm_compose::mirror_paint::Buffer;
use wm_kms::plan::Plan;
use wm_kms::plan::Result;
use wm_kms_scanout::blobs::Blobs;

pub(super) struct Prepared {
    pub plan: Plan,
    pub buffers: [Buffer; 2],
    pub blobs: Blobs,
    pub initial: drm::AtomicRequest,
    pub flip: drm::AtomicRequest,
    pub fb: drm::ScalarProperty,
    pub vrr: Option<drm::ScalarProperty>,
    pub cursor_plane: Option<CursorPlane>,
}

impl Prepared {
    pub(super) fn new(plan: Plan) -> Result<Self> {
        let card = &plan.card;
        let format = plan
            .color
            .hdr
            .as_ref()
            .map_or(wm_kms::plan::FORMAT, |h| h.format);
        let buffers = Buffer::pair(&plan, format)?;
        let blobs = Blobs::new(
            card.clone(),
            &plan.mode,
            plan.color.hdr.as_ref().map(|hdr| hdr.metadata.as_slice()),
        )?;
        let mut initial = card.atomic_request();
        let mut flip = card.atomic_request();
        let mut fb = None;
        let mut vrr = None;
        let cursor_plane = cursor::plane(&plan)?;
        let image = cursor_plane.as_ref().map(|plane| plane.images.fb());

        for (obj, key, id, value) in &plan.props {
            let prop = card.scalar_property(*id)?;
            if Some(*obj) == plan.cursor {
                let value = match key.as_str() {
                    "FB_ID" => image.unwrap_or(0).into(),
                    "CRTC_ID" if image.is_none() => 0,
                    _ => *value,
                };
                initial.set(*obj, &prop, value)?;
                if image.is_some() && matches!(key.as_str(), "CRTC_X" | "CRTC_Y") {
                    flip.set(*obj, &prop, value)?;
                }
                continue;
            }

            let value = match key.as_str() {
                "MODE_ID" => blobs.mode().into(),
                "HDR_OUTPUT_METADATA" => blobs.hdr().into(),
                "FB_ID" => buffers[0].fb_id().into(),
                _ => *value,
            };
            initial.set(*obj, &prop, value)?;

            match key.as_str() {
                "FB_ID" => {
                    flip.set(*obj, &prop, value)?;
                    fb = Some(prop);
                }
                "VRR_ENABLED" => {
                    flip.set(*obj, &prop, 0)?;
                    vrr = Some(prop);
                }
                _ => {}
            }
        }

        Ok(Self {
            plan,
            buffers,
            blobs,
            initial,
            flip,
            fb: fb.ok_or("no FB_ID")?,
            vrr,
            cursor_plane,
        })
    }

    pub(super) fn test_modeset(&self) -> Result<()> {
        initial_request(&self.plan, &self.initial)?
            .commit(drm::TEST_ONLY | drm::ALLOW_MODESET, 0)
            .map_err(|error| format!("TEST_ONLY check rejected the modeset ({error})").into())
    }
}

/// A full modeset detaches any old overlay or cursor outside the selected planes.
pub(super) fn initial_request(
    plan: &Plan,
    initial: &drm::AtomicRequest,
) -> Result<drm::AtomicRequest> {
    let mut request = initial.clone();
    detach_others(plan, &mut request, plan.cursor)?;
    Ok(request)
}

/// The final neutral frame keeps only the primary plane.
pub(super) fn detach_others(
    plan: &Plan,
    request: &mut drm::AtomicRequest,
    cursor: Option<u32>,
) -> Result<()> {
    for id in plan.card.plane_ids()? {
        if id == plan.plane || Some(id) == cursor {
            continue;
        }
        let plane = plan.card.plane(id)?;
        if plane.crtc == plan.crtc {
            for key in ["FB_ID", "CRTC_ID"] {
                let prop = plane
                    .properties
                    .get(key)
                    .ok_or("missing plane attachment property")?;
                request.set(id, &plan.card.scalar_property(prop.id)?, 0)?;
            }
        }
    }
    Ok(())
}

impl Head<'_> {
    /// Preparation and timer disarm succeeded; installation performs no fallible work.
    pub(super) fn install(&mut self, prepared: Prepared, state: &mut State) {
        self.vblank.cancel(state);
        retire_scanout(state, &self.plan.card);
        let buffers = std::mem::replace(&mut self.buffers, prepared.buffers);
        let cursor = std::mem::replace(&mut self.pointer.plane, prepared.cursor_plane);
        retire_buffers(state, self.plan.crtc, buffers, cursor);
        self.clips.reset(&self.plan.card);
        self.plan = prepared.plan;
        // The new requests hold bypass tables: the stage is offered to them afresh.
        self.crtc_color = super::crtc_color::CrtcColor::new(&self.plan);
        self.blobs = prepared.blobs;
        self.initial = prepared.initial;
        self.flip = prepared.flip;
        self.fb = prepared.fb;
        self.vrr.property = prepared.vrr;
        self.next = 0;
        self.modeset = true;
        if self.pending.take().is_some() {
            state.finish_dma_release();
        }

        self.flip_mode = wm_scanout_model::flip_mode::FlipMode::Vsync;
        self.retry_flip.cancel();
        self.pace.timing = self.plan.timing();
        self.pace.deadline = None;
        self.pace.due = true;
        self.pointer.moved = true;
        self.scanout_device = None;
        self.shown.client = false;
        self.shown.gpu = false;
        self.shown.gpu_flips.reset();
        self.pointer.flip = None;
        self.pointer.generation = 0;
        // The actual color/VRR obligations, card watch, input owners, vblank allocator
        // and displayed client lease survive. A normal flip replaces `displayed`.
    }
}
