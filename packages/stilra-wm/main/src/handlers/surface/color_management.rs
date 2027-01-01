use crate::handlers::*;
use crate::state::access::AccessState as _;
use crate::state::lifecycle::cleanup::LifecycleCleanupState as _;
use crate::user_data::Data;
use std::sync::Mutex;
use wayland_protocols::wp::color_management::v1::server::wp_color_management_output_v1 as output;
use wayland_protocols::wp::color_management::v1::server::wp_color_management_surface_feedback_v1 as feedback;
use wayland_protocols::wp::color_management::v1::server::wp_color_management_surface_v1 as managed;
use wayland_protocols::wp::color_management::v1::server::wp_color_manager_v1 as manager;
use wayland_protocols::wp::color_management::v1::server::wp_image_description_creator_params_v1 as params;
use wayland_protocols::wp::color_management::v1::server::wp_image_description_info_v1 as info;
use wayland_protocols::wp::color_management::v1::server::wp_image_description_v1 as image;

use stilra_color::ColorDescription;
use stilra_color::Primaries;
use stilra_color::Transfer;
use wl_surface::WlSurface;
mod creator;
mod description;
mod surface;
use description::Image;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpColorManagerV1, _>(1, Data(()));
}
global!(manager::WpColorManagerV1, |_s, obj| {
    use manager::Feature::*;
    use manager::RenderIntent;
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

#[cfg(feature = "unit-tests")]
use wm_view_model::color_protocol::MAX_FEEDBACK_PER_CLIENT;
#[cfg(feature = "unit-tests")]
use wm_view_model::color_protocol::MAX_OUTPUTS_PER_CLIENT;
#[cfg(feature = "unit-tests")]
use wm_view_model::color_protocol::OutputColor;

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
                let feedback = init.init(id, Data(surface.clone()));
                s.displays.color.track_feedback(feedback, surface);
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

/// An image description the compositor sends for `color` under the identity `id`.
fn described(color: ColorDescription, id: u32) -> Image {
    Image {
        color,
        id,
        information: true,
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
            let object = &self.displays.color.feedback[index].1;
            let preferred = self
                .surfaces
                .iter()
                .find(|surface| surface.obj == *object)
                .and_then(|surface| surface.output);
            let image = self.output_description(preferred).id;
            self.displays.color.feedback[index]
                .0
                .preferred_changed(image);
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
        let several = self.views.color_of(id, self.render.output_color.as_deref());
        let sdr = several.is_none() && self.sdr_description(id);
        let c = &mut self.displays.color;

        match several {
            Some(color) => described(color, c.id_of(color)),
            None if sdr => described(ColorDescription::default(), c.sdr_id()),
            None => described(c.description, c.current_id()),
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
