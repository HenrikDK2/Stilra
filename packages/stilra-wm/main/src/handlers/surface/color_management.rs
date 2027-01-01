use crate::handlers::*;
use crate::user_data::Data;
use std::sync::Mutex;
use wayland_protocols::wp::color_management::v1::server::{
    wp_color_management_output_v1 as output, wp_color_management_surface_feedback_v1 as feedback,
    wp_color_management_surface_v1 as managed, wp_color_manager_v1 as manager,
    wp_image_description_creator_params_v1 as params, wp_image_description_info_v1 as info,
    wp_image_description_v1 as image,
};

use stilra_color::{ColorDescription, Primaries, Transfer};
use wl_surface::WlSurface;
mod creator;
mod description;
mod surface;
use description::Image;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpColorManagerV1, _>(1, Data(()));
}
global!(manager::WpColorManagerV1, |_s, obj| {
    use manager::{Feature::*, RenderIntent};
    obj.supported_intent(RenderIntent::Perceptual);

    for f in [Parametric, SetLuminances, SetMasteringDisplayPrimaries] {
        obj.supported_feature(f);
    }

    for &(p, _) in crate::commit::color::PRIMARIES {
        obj.supported_primaries_named(p);
    }

    for &(t, _) in description::TRANSFERS {
        obj.supported_tf_named(t);
    }

    obj.done();
});

/// Most color-management output objects one client may track at once.
const MAX_OUTPUTS_PER_CLIENT: usize = 32;
/// Hard cap across all clients on tracked color-management output objects.
const MAX_TOTAL_OUTPUTS: usize = 256;
/// Most color-management surface-feedback objects one client may track at once.
const MAX_FEEDBACK_PER_CLIENT: usize = 64;
/// Hard cap across all clients on tracked color-management surface-feedback objects.
const MAX_TOTAL_FEEDBACK: usize = 512;

/// Most descriptions of other monitors remembered for their identity.
const MAX_DESCRIBED: usize = 32;

fn client_count<R: Resource>(items: &[R], new: &R) -> usize {
    items
        .iter()
        .filter(|item| item.is_alive() && item.id().same_client_as(&new.id()))
        .count()
}

requests!(
    manager::WpColorManagerV1,
    Data<()>,
    |s, obj, req, _ud, init| {
        use manager::Request::*;

        match req {
            GetOutput { id, output } => {
                let output = crate::output::outputs::output_id(&output);
                s.displays.color.track_output(init.init(id, Data(output)));
            }
            GetSurface { id, surface } => {
                init.init(id, Data(surface.clone()));

                if let Some(w) = s.surface_mut(&surface) {
                    let color = w.hints.color.get_or_insert_with(Default::default);

                    if color.managed {
                        obj.post_error(manager::Error::SurfaceExists, "surface already managed");
                    } else {
                        color.managed = true;
                    }
                }
            }
            GetSurfaceFeedback { id, surface } => {
                s.displays
                    .color
                    .track_feedback(init.init(id, Data(surface)));
            }
            CreateParametricCreator { obj } => {
                init.init(obj, Data(Mutex::new(creator::Params::default())));
            }
            Destroy => {}
            _ => obj.post_error(
                manager::Error::UnsupportedFeature,
                "unsupported color feature",
            ),
        }
    }
);

#[cfg(feature = "unit-tests")]
mod tests;

#[derive(Default)]
pub struct OutputColor {
    description: ColorDescription,
    identity: u32,
    /// Image descriptions of other monitors while several are lit, newest last.
    others: Vec<(ColorDescription, u32)>,
    sdr_identity: u32,
    serial: u32,
    pending_done: Vec<info::WpImageDescriptionInfoV1>,
    outputs: Vec<output::WpColorManagementOutputV1>,
    feedback: Vec<feedback::WpColorManagementSurfaceFeedbackV1>,
}

impl OutputColor {
    fn track_output(&mut self, handle: output::WpColorManagementOutputV1) -> bool {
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

    fn track_feedback(&mut self, handle: feedback::WpColorManagementSurfaceFeedbackV1) -> bool {
        if self.feedback.len() >= MAX_FEEDBACK_PER_CLIENT {
            self.feedback.retain(|entry| {
                entry.is_alive()
                    && entry
                        .data::<Data<WlSurface>>()
                        .is_some_and(|surface| surface.is_alive())
            });
        }
        if self.feedback.len() >= MAX_TOTAL_FEEDBACK
            || client_count(&self.feedback, &handle) >= MAX_FEEDBACK_PER_CLIENT
        {
            return false;
        }
        self.feedback.push(handle);
        true
    }

    fn next_id(&mut self) -> u32 {
        // Zero means unassigned; a wrapped serial only repeats after 2^32 images.
        self.serial = self.serial.wrapping_add(1).max(1);
        self.serial
    }

    fn image(&mut self) -> Image {
        if self.identity == 0 {
            self.identity = self.next_id();
        }

        Image {
            color: self.description,
            id: self.identity,
            information: true,
        }
    }

    /// The image of a monitor with the colours `color`, one identity for equal ones.
    fn image_of(&mut self, color: ColorDescription) -> Image {
        if color == self.description {
            return self.image();
        }

        // perf-ok: small fixed list (`MAX_DESCRIBED`).
        let known = self.others.iter().find(|(known, _)| *known == color);
        let id = known.map(|(_, id)| *id).unwrap_or_else(|| {
            let id = self.next_id();

            if self.others.len() == MAX_DESCRIBED {
                self.others.remove(0);
            }

            self.others.push((color, id));
            id
        });

        Image {
            color,
            id,
            information: true,
        }
    }

    fn sdr_image(&mut self) -> Image {
        if self.sdr_identity == 0 {
            self.sdr_identity = self.next_id();
        }

        Image {
            color: ColorDescription::default(),
            id: self.sdr_identity,
            information: true,
        }
    }

    pub(crate) fn flush_pending_done(&mut self) -> bool {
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

    pub fn cleanup(&mut self) {
        if self.pending_done.is_empty() && self.outputs.is_empty() && self.feedback.is_empty() {
            return;
        }

        self.flush_pending_done();
        self.outputs.retain(Resource::is_alive);
        self.feedback.retain(|f| {
            f.is_alive()
                && f.data::<Data<WlSurface>>()
                    .is_some_and(|surface| surface.is_alive())
        });
    }

    /// The surface shows on another monitor. `sdr` is whether that one is an SDR part of an
    /// HDR frame, `color` what it shows when each monitor has its own.
    pub(crate) fn surface_preferred(
        &mut self,
        surface: &WlSurface,
        sdr: bool,
        color: Option<ColorDescription>,
    ) {
        let id = match color {
            Some(color) => self.image_of(color).id,
            None if sdr => self.sdr_image().id,
            None => self.image().id,
        };

        for feedback in &self.feedback {
            if feedback.is_alive()
                && feedback.data::<Data<WlSurface>>().map(|data| &data.0) == Some(surface)
            {
                feedback.preferred_changed(id);
            }
        }
    }
}

pub(crate) trait ColorState {
    fn set_output_color(&mut self, description: ColorDescription);

    fn announce_output_color(&mut self);
}

impl ColorState for State {
    fn set_output_color(&mut self, description: ColorDescription) {
        // Each monitor has its own; the views know them.
        if self.views.several() {
            return self.announce_output_color();
        }

        let c = &mut self.displays.color;

        if c.description == description {
            return;
        }

        c.description = description;
        c.identity = c.next_id();
        self.announce_output_color();
    }

    fn announce_output_color(&mut self) {
        self.displays.color.cleanup();

        for output in &self.displays.color.outputs {
            output.image_description_changed();
        }

        for out in &self.displays.wl {
            if out.is_alive() && out.version() >= 2 {
                out.done();
            }
        }

        for index in 0..self.displays.color.feedback.len() {
            let preferred = self.displays.color.feedback[index]
                .data::<Data<WlSurface>>()
                .and_then(|object| self.surfaces.iter().find(|surface| surface.obj == object.0))
                .and_then(|surface| surface.output);
            let image = self.output_description(preferred).id;
            self.displays.color.feedback[index].preferred_changed(image);
        }
    }
}

trait ColorStateLocal {
    fn sdr_description(&self, id: Option<u32>) -> bool;

    fn output_description(&mut self, id: Option<u32>) -> Image;
}

impl ColorStateLocal for State {
    fn sdr_description(&self, id: Option<u32>) -> bool {
        self.hdr.per_output.is_some()
            && self.render.output_color.is_some()
            && id
                .and_then(|id| self.output_by_id(id))
                .is_some_and(|output| !output.hdr)
    }

    fn output_description(&mut self, id: Option<u32>) -> Image {
        if let Some(color) = self.views.color_of(id, &self.render) {
            self.displays.color.image_of(color)
        } else if self.sdr_description(id) {
            self.displays.color.sdr_image()
        } else {
            self.displays.color.image()
        }
    }
}
tracked_requests!(
    output::WpColorManagementOutputV1,
    Data<u32>,
    |s, _obj, req, id, init| {
        if let output::Request::GetImageDescription { image_description } = req {
            s.output_description(Some(id.0))
                .ready(image_description, init);
        }
    }
);
tracked_requests!(
    feedback::WpColorManagementSurfaceFeedbackV1,
    Data<WlSurface>,
    |s, obj, req, wl, init| {
        match req {
            feedback::Request::GetPreferred { image_description }
            | feedback::Request::GetPreferredParametric { image_description } => {
                if wl.is_alive() {
                    let output = s
                        .surfaces
                        .iter()
                        .find(|surface| surface.obj == wl.0)
                        .and_then(|surface| surface.output);
                    s.output_description(output).ready(image_description, init);
                } else {
                    obj.post_error(feedback::Error::Inert, "surface destroyed");
                }
            }
            _ => {}
        }
    }
);
