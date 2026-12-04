use super::*;
use std::sync::Mutex;
use wayland_protocols::wp::color_management::v1::server::{
    wp_color_management_output_v1 as output, wp_color_management_surface_feedback_v1 as feedback,
    wp_color_management_surface_v1 as managed, wp_color_manager_v1 as manager,
    wp_image_description_creator_params_v1 as params, wp_image_description_info_v1 as info,
    wp_image_description_v1 as image,
};
use wl_surface::WlSurface;
use wm_color::{ColorDescription, Primaries, Transfer};
mod creator;
mod description;
mod surface;
use description::Image;
pub use surface::{ColorChange, SurfaceColor, cache};

pub fn register(d: &DisplayHandle) {
    d.create_global::<State, manager::WpColorManagerV1, _>(1, ());
}
global!(manager::WpColorManagerV1, |_s, obj| {
    use manager::{Feature::*, RenderIntent};
    obj.supported_intent(RenderIntent::Perceptual);
    for f in [Parametric, SetLuminances, SetMasteringDisplayPrimaries] {
        obj.supported_feature(f);
    }
    for &(p, _) in description::PRIMARIES {
        obj.supported_primaries_named(p);
    }
    for &(t, _) in description::TRANSFERS {
        obj.supported_tf_named(t);
    }
    obj.done();
});

requests!(manager::WpColorManagerV1, (), |s, obj, req, _ud, init| {
    use manager::Request::*;
    match req {
        GetOutput { id, .. } => s.color_protocol.outputs.push(init.init(id, ())),
        GetSurface { id, surface } => {
            init.init(id, surface.clone());
            if let Some(w) = s.surface_mut(&surface) {
                let color = w.color.get_or_insert_with(Default::default);
                if color.managed {
                    obj.post_error(manager::Error::SurfaceExists, "surface already managed");
                } else {
                    color.managed = true;
                }
            }
        }
        GetSurfaceFeedback { id, surface } => {
            let f = init.init(id, surface);
            s.color_protocol.feedback.push(f);
        }
        CreateParametricCreator { obj } => {
            init.init(obj, Mutex::new(creator::Params::default()));
        }
        Destroy => {}
        _ => obj.post_error(
            manager::Error::UnsupportedFeature,
            "unsupported color feature",
        ),
    }
});

#[derive(Default)]
pub struct OutputColor {
    description: ColorDescription,
    identity: u32,
    serial: u32,
    pending_done: Vec<info::WpImageDescriptionInfoV1>,
    outputs: Vec<output::WpColorManagementOutputV1>,
    feedback: Vec<feedback::WpColorManagementSurfaceFeedbackV1>,
}
impl OutputColor {
    fn next_id(&mut self) -> u32 {
        self.serial = self
            .serial
            .checked_add(1)
            .expect("color identity exhausted");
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
    pub fn cleanup(&mut self) {
        // The Wayland backend installs new object data after the request returns.
        for info in self.pending_done.drain(..).filter(Resource::is_alive) {
            info.done();
        }
        self.outputs.retain(Resource::is_alive);
        self.feedback
            .retain(|f| f.is_alive() && f.data::<WlSurface>().is_some_and(Resource::is_alive));
    }
}
impl State {
    #[allow(dead_code)] // Called by the output configuration slice.
    pub fn set_output_color(&mut self, description: ColorDescription) {
        let c = &mut self.color_protocol;
        if c.description == description {
            return;
        }
        c.description = description;
        c.identity = c.next_id();
        c.cleanup();
        for output in &c.outputs {
            output.image_description_changed();
        }
        for out in &self.outputs {
            if out.is_alive() && out.version() >= 2 {
                out.done();
            }
        }
        for f in &c.feedback {
            f.preferred_changed(c.identity);
        }
    }
}
requests!(
    output::WpColorManagementOutputV1,
    (),
    |s, _obj, req, _ud, init| {
        if let output::Request::GetImageDescription { image_description } = req {
            s.color_protocol.image().ready(image_description, init);
        }
    }
);
requests!(
    feedback::WpColorManagementSurfaceFeedbackV1,
    WlSurface,
    |s, obj, req, wl, init| {
        match req {
            feedback::Request::GetPreferred { image_description }
            | feedback::Request::GetPreferredParametric { image_description } => {
                if wl.is_alive() {
                    s.color_protocol.image().ready(image_description, init);
                } else {
                    obj.post_error(feedback::Error::Inert, "surface destroyed");
                }
            }
            _ => {}
        }
    }
);
