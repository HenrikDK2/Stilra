use crate::handlers::cleanup::LifecycleCleanupState as _;
use crate::handlers::*;
use crate::render::color_announce::ColorState as _;
use crate::state::access::AccessState as _;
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

/// The image description a client receives for an output.
fn image((color, id): (ColorDescription, u32)) -> Image {
    Image {
        color,
        id,
        information: true,
    }
}

tracked_requests!(
    output::WpColorManagementOutputV1,
    Data<u32>,
    |s, _obj, req, id, init| {
        if let output::Request::GetImageDescription { image_description } = req {
            image(s.output_identity(Some(id.0))).ready(image_description, init);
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
                    image(s.output_identity(output)).ready(image_description, init);
                } else {
                    obj.post_error(feedback::Error::Inert, "surface destroyed");
                }
            }
            _ => {}
        }
    }
);
