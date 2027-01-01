//! Color-management protocol objects and the identities of the image descriptions sent to
//! them. The compositor builds the images and answers the requests.
use stilra_color::ColorDescription;
use wayland_protocols::wp::color_management::v1::server::{
    wp_color_management_output_v1 as output, wp_color_management_surface_feedback_v1 as feedback,
    wp_image_description_info_v1 as info,
};
use wayland_server::Resource;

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

pub fn client_count<R: Resource>(items: &[R], new: &R) -> usize {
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
    pub feedback: Vec<feedback::WpColorManagementSurfaceFeedbackV1>,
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
}
