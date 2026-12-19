use crate::handlers::*;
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

/// Most color-management output objects one client may track at once.
const MAX_OUTPUTS_PER_CLIENT: usize = 32;
/// Most color-management surface-feedback objects one client may track at once.
const MAX_FEEDBACK_PER_CLIENT: usize = 64;

fn client_count<R: Resource>(items: &[R], new: &R) -> usize {
    items
        .iter()
        .filter(|item| item.is_alive() && item.id().same_client_as(&new.id()))
        .count()
}

requests!(manager::WpColorManagerV1, (), |s, obj, req, _ud, init| {
    use manager::Request::*;

    match req {
        GetOutput { id, output } => {
            let output = crate::handlers::output::output_id(&output);
            let handle = init.init(id, output);
            if client_count(&s.color_protocol.outputs, &handle) >= MAX_OUTPUTS_PER_CLIENT {
                s.color_protocol.outputs.retain(Resource::is_alive);
            }
            if client_count(&s.color_protocol.outputs, &handle) < MAX_OUTPUTS_PER_CLIENT {
                s.color_protocol.outputs.push(handle);
            }
        }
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
            if client_count(&s.color_protocol.feedback, &f) >= MAX_FEEDBACK_PER_CLIENT {
                s.color_protocol.feedback.retain(|entry| {
                    entry.is_alive() && entry.data::<WlSurface>().is_some_and(Resource::is_alive)
                });
            }
            if client_count(&s.color_protocol.feedback, &f) < MAX_FEEDBACK_PER_CLIENT {
                s.color_protocol.feedback.push(f);
            }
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

#[cfg(feature = "unit-tests")]
mod tests {
    use super::OutputColor;

    #[stilra_unit::test]
    fn identity_serial_wraps_without_panic() {
        let mut color = OutputColor {
            serial: u32::MAX,
            ..OutputColor::default()
        };

        assert_ne!(color.next_id(), 0);
    }

    #[stilra_unit::test]
    fn per_client_limits_are_bounded() {
        assert!(super::MAX_OUTPUTS_PER_CLIENT > 0);
        assert!(super::MAX_FEEDBACK_PER_CLIENT > 0);
    }
}

#[derive(Default)]
pub struct OutputColor {
    description: ColorDescription,
    identity: u32,
    sdr_identity: u32,
    serial: u32,
    pending_done: Vec<info::WpImageDescriptionInfoV1>,
    outputs: Vec<output::WpColorManagementOutputV1>,
    feedback: Vec<feedback::WpColorManagementSurfaceFeedbackV1>,
}

impl OutputColor {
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

    pub fn cleanup(&mut self) {
        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("wm-cleanup-skip-empty")
            && self.pending_done.is_empty()
            && self.outputs.is_empty()
            && self.feedback.is_empty()
        {
            stilra_sys::opt_active!("wm-cleanup-skip-empty");
            return;
        }
        // The Wayland backend installs new object data after the request returns.
        for info in self.pending_done.drain(..).filter(Resource::is_alive) {
            info.done();
        }

        self.outputs.retain(Resource::is_alive);
        self.feedback
            .retain(|f| f.is_alive() && f.data::<WlSurface>().is_some_and(Resource::is_alive));
    }

    pub(crate) fn surface_preferred(&mut self, surface: &WlSurface, sdr: bool) {
        let id = if sdr {
            self.sdr_image().id
        } else {
            self.image().id
        };

        for feedback in &self.feedback {
            if feedback.is_alive() && feedback.data::<WlSurface>() == Some(surface) {
                feedback.preferred_changed(id);
            }
        }
    }
}

impl State {
    pub fn set_output_color(&mut self, description: ColorDescription) {
        let c = &mut self.color_protocol;

        if c.description == description {
            return;
        }

        c.description = description;
        c.identity = c.next_id();
        self.announce_output_color();
    }

    pub(crate) fn announce_output_color(&mut self) {
        self.color_protocol.cleanup();

        for output in &self.color_protocol.outputs {
            output.image_description_changed();
        }

        for out in &self.wl_outputs {
            if out.is_alive() && out.version() >= 2 {
                out.done();
            }
        }

        let sdr = self.color_protocol.sdr_image().id;
        let output = self.color_protocol.image().id;

        for feedback in &self.color_protocol.feedback {
            let preferred = feedback
                .data::<WlSurface>()
                .and_then(|object| self.surfaces.iter().find(|surface| surface.obj == *object))
                .and_then(|surface| surface.output);
            feedback.preferred_changed(if self.sdr_description(preferred) {
                sdr
            } else {
                output
            });
        }
    }

    fn sdr_description(&self, id: Option<u32>) -> bool {
        self.per_output_hdr.is_some()
            && self.render.output_color.is_some()
            && id
                .and_then(|id| self.output_by_id(id))
                .is_some_and(|output| !output.hdr)
    }

    fn output_description(&mut self, id: Option<u32>) -> Image {
        if self.sdr_description(id) {
            self.color_protocol.sdr_image()
        } else {
            self.color_protocol.image()
        }
    }
}
requests!(
    output::WpColorManagementOutputV1,
    u32,
    |s, _obj, req, id, init| {
        if let output::Request::GetImageDescription { image_description } = req {
            s.output_description(Some(*id))
                .ready(image_description, init);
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
                    let output = s
                        .surfaces
                        .iter()
                        .find(|surface| surface.obj == *wl)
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
