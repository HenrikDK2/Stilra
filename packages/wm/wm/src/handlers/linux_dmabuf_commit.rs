//! State of a commit deferred behind its dma-buf fence or copy (`State::defer_dma`).
use crate::{effects::Region, state::Surface};

use std::os::fd::OwnedFd;
use wayland_protocols::wp::presentation_time::server::wp_presentation_feedback;
use wayland_server::protocol::{wl_buffer::WlBuffer, wl_callback::WlCallback};

#[derive(Default)]
pub(super) struct Color {
    pub(super) description: Option<Option<stilra_color::ColorDescription>>,
    pub(super) pending: Option<crate::handlers::color_representation::PendingRepresentation>,
    pub(super) cached: Option<crate::handlers::color_representation::SurfaceRepresentation>,
}

pub(super) struct Commit {
    // Keep any shm attachment busy while an earlier dma-buf fence is pending.
    pub(super) shm_lease: Option<crate::render::direct::DirectPresent>,
    pub(super) presentation: Vec<wp_presentation_feedback::WpPresentationFeedback>,
    pub(super) hint: Option<bool>,
    pub(super) blur: Option<Region>,
    pub(super) alpha: Option<u32>,
    pub(super) content: Option<crate::handlers::content_type::Kind>,
    pub(super) color: Color,
    pub(super) fence: Option<OwnedFd>,
    pub(super) needs_copy: bool,
    /// The buffer came with an explicit acquire point (`fence` waits on it).
    pub(super) explicit: bool,
    pub(super) buffer: Option<Option<WlBuffer>>,
    pub(super) damage: Vec<wm_core::layout::Rect>,
    pub(super) callbacks: Vec<WlCallback>,
    pub(super) opaque: Option<Region>,
    pub(super) limits: wm_core::floating::Limits,
    pub(super) layer: crate::state::layers::LayerLayout,
    pub(super) serial: Option<u64>,
}

impl Commit {
    // Exchange just the state owned by this commit. Requests received while its
    // fence is pending stay on the surface for the next commit.
    pub(super) fn swap(&mut self, surface: &mut Surface) {
        let feedback = if surface.sub.is_some() {
            &mut surface.presentation.cached
        } else {
            &mut surface.presentation.pending
        };
        std::mem::swap(feedback, &mut self.presentation);
        std::mem::swap(
            surface.tearing.commit_slot(surface.sub.is_some()),
            &mut self.hint,
        );
        std::mem::swap(
            surface.blur.commit_slot(surface.sub.is_some()),
            &mut self.blur,
        );
        std::mem::swap(
            surface.alpha_modifier.commit_slot(surface.sub.is_some()),
            &mut self.alpha,
        );
        std::mem::swap(
            surface.content_type.commit_slot(surface.sub.is_some()),
            &mut self.content,
        );

        if surface.color.is_some() || self.color.description.is_some() {
            let color = surface.color.get_or_insert_with(Default::default);

            let slot = if surface.sub.is_some() {
                &mut color.cached
            } else {
                &mut color.pending
            };
            std::mem::swap(slot, &mut self.color.description);
        }

        if surface.representation.is_some()
            || self.color.pending.is_some()
            || self.color.cached.is_some()
        {
            let repr = surface.representation.get_or_insert_with(Default::default);

            if surface.sub.is_some() {
                std::mem::swap(&mut repr.cached, &mut self.color.cached)
            } else {
                std::mem::swap(&mut repr.pending, &mut self.color.pending)
            }
        }

        std::mem::swap(&mut self.buffer, &mut surface.pending);
        let damage = std::mem::take(&mut self.damage);
        self.damage.extend(surface.damage.iter());
        surface.damage.clear();

        for rect in damage {
            surface.damage.add(rect)
        }

        std::mem::swap(&mut self.opaque, &mut surface.pending_opaque);
        std::mem::swap(&mut self.limits, &mut surface.pending_limits);
        std::mem::swap(&mut self.layer, &mut surface.pending_layer);
        std::mem::swap(&mut self.serial, &mut surface.xpending);
    }
}
