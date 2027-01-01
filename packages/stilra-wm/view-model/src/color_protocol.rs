//! Color-management protocol objects and the identities of the image descriptions sent to
//! them. The compositor builds the images and answers the requests.
use stilra_color::ColorDescription;
use wayland_protocols::wp::color_management::v1::server::{
    wp_color_management_output_v1 as output, wp_color_management_surface_feedback_v1 as feedback,
    wp_image_description_info_v1 as info,
};
use wayland_server::{Resource, protocol::wl_surface::WlSurface};

/// Most color-management output objects one client may track at once.
pub const MAX_OUTPUTS_PER_CLIENT: usize = 32;
/// Hard cap across all clients on tracked color-management output objects.
pub const MAX_TOTAL_OUTPUTS: usize = 256;
/// Most color-management surface-feedback objects one client may track at once.
pub const MAX_FEEDBACK_PER_CLIENT: usize = 64;
/// Hard cap across all clients on tracked color-management surface-feedback objects.
pub const MAX_TOTAL_FEEDBACK: usize = 512;

/// Most descriptions of other monitors remembered for their identity.
pub const MAX_DESCRIBED: usize = 32;

fn client_count<R: Resource>(items: &[R], new: &R) -> usize {
    items
        .iter()
        .filter(|item| item.is_alive() && item.id().same_client_as(&new.id()))
        .count()
}

#[derive(Default)]
pub struct OutputColor {
    pub description: ColorDescription,
    pub identity: u32,
    /// Image descriptions of other monitors while several are lit, newest last.
    pub others: Vec<(ColorDescription, u32)>,
    pub sdr_identity: u32,
    pub serial: u32,
    pub pending_done: Vec<info::WpImageDescriptionInfoV1>,
    pub outputs: Vec<output::WpColorManagementOutputV1>,
    /// Surface-feedback objects with the surface each one reports on.
    pub feedback: Vec<(feedback::WpColorManagementSurfaceFeedbackV1, WlSurface)>,
}

impl OutputColor {
    pub fn track_output(&mut self, handle: output::WpColorManagementOutputV1) -> bool {
        if self.outputs.len() >= MAX_OUTPUTS_PER_CLIENT {
            self.outputs.retain(Resource::is_alive);
        }
        if self.outputs.len() >= MAX_TOTAL_OUTPUTS
            || client_count(&self.outputs, &handle) >= MAX_OUTPUTS_PER_CLIENT
        {
            return false;
        }

        self.outputs.push(handle);
        true
    }

    pub fn next_id(&mut self) -> u32 {
        // Zero means unassigned; a wrapped serial only repeats after 2^32 images.
        self.serial = self.serial.wrapping_add(1).max(1);
        self.serial
    }

    pub fn flush_pending_done(&mut self) -> bool {
        if self.pending_done.is_empty() {
            return false;
        }

        let mut sent = false;

        // The Wayland backend installs new object data after the request returns.
        for info in self.pending_done.drain(..).filter(Resource::is_alive) {
            info.done();
            sent = true;
        }

        sent
    }

    pub fn track_feedback(
        &mut self,
        handle: feedback::WpColorManagementSurfaceFeedbackV1,
        surface: WlSurface,
    ) -> bool {
        if self.feedback.len() >= MAX_FEEDBACK_PER_CLIENT {
            self.feedback
                .retain(|(entry, surface)| entry.is_alive() && surface.is_alive());
        }

        let same_client = self
            .feedback
            .iter()
            .filter(|(entry, _)| entry.is_alive() && entry.id().same_client_as(&handle.id()))
            .count();

        if self.feedback.len() >= MAX_TOTAL_FEEDBACK || same_client >= MAX_FEEDBACK_PER_CLIENT {
            return false;
        }

        self.feedback.push((handle, surface));
        true
    }

    /// Identity of the current description, assigned on first use.
    pub fn current_id(&mut self) -> u32 {
        if self.identity == 0 {
            self.identity = self.next_id();
        }

        self.identity
    }

    /// Identity for a monitor with the colours `color`, one for equal ones.
    pub fn id_of(&mut self, color: ColorDescription) -> u32 {
        if color == self.description {
            return self.current_id();
        }

        // perf-ok: small fixed list (`MAX_DESCRIBED`).
        let known = self.others.iter().find(|(known, _)| *known == color);
        known.map(|(_, id)| *id).unwrap_or_else(|| {
            let id = self.next_id();

            if self.others.len() == MAX_DESCRIBED {
                self.others.remove(0);
            }

            self.others.push((color, id));
            id
        })
    }

    /// Identity of the SDR description.
    pub fn sdr_id(&mut self) -> u32 {
        if self.sdr_identity == 0 {
            self.sdr_identity = self.next_id();
        }

        self.sdr_identity
    }

    pub fn cleanup(&mut self) {
        if self.pending_done.is_empty() && self.outputs.is_empty() && self.feedback.is_empty() {
            return;
        }

        self.flush_pending_done();
        self.outputs.retain(Resource::is_alive);
        self.feedback
            .retain(|(feedback, surface)| feedback.is_alive() && surface.is_alive());
    }

    /// The surface shows on another monitor. `sdr` is whether that one is an SDR part of an
    /// HDR frame, `color` what it shows when each monitor has its own.
    pub fn surface_preferred(
        &mut self,
        surface: &WlSurface,
        sdr: bool,
        color: Option<ColorDescription>,
    ) {
        let id = match color {
            Some(color) => self.id_of(color),
            None if sdr => self.sdr_id(),
            None => self.current_id(),
        };

        for (feedback, shown) in &self.feedback {
            if feedback.is_alive() && shown == surface {
                feedback.preferred_changed(id);
            }
        }
    }
}
