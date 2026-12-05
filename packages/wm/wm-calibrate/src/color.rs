use crate::State;
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop, globals::GlobalList,
    protocol::wl_surface::WlSurface,
};

use wayland_protocols::wp::color_management::v1::client::{
    wp_color_management_surface_feedback_v1 as feedback, wp_color_management_surface_v1 as managed,
    wp_color_manager_v1 as manager, wp_image_description_info_v1 as info,
    wp_image_description_v1 as image,
};

/// Surface color-management state used to detect a BT.2020/PQ output.
#[derive(Default)]
pub struct Color {
    surface: Option<managed::WpColorManagementSurfaceV1>,
    /// Preferred description of the output; events for other descriptions are stale.
    preferred: Option<image::WpImageDescriptionV1>,
    bt2020: bool,
    st2084: bool,
    /// True while the surface is tagged with the output's PQ description.
    pub pq: bool,
}

/// Binds color management and requests the output's preferred description.
///
/// Returns a default (non-PQ) `Color` when the compositor lacks the protocol.
pub fn configure_color(
    globals: &GlobalList,
    surface: &WlSurface,
    queue: &QueueHandle<State>,
) -> Color {
    // TODO(HDR output): verify PQ patches on-panel once wm publishes the
    // active BT.2020/PQ output description through surface feedback.
    let Ok(color_manager) = globals.bind::<manager::WpColorManagerV1, _, _>(queue, 1..=1, ())
    else {
        return Color::default();
    };
    let color_surface = color_manager.get_surface(surface, queue, ());
    let surface_feedback = color_manager.get_surface_feedback(surface, queue, ());
    let preferred = surface_feedback.get_preferred(queue, ());

    color_manager.destroy();

    Color {
        surface: Some(color_surface),
        preferred: Some(preferred),
        ..Color::default()
    }
}

delegate_noop!(State: ignore manager::WpColorManagerV1);
delegate_noop!(State: ignore managed::WpColorManagementSurfaceV1);

impl Dispatch<feedback::WpColorManagementSurfaceFeedbackV1, ()> for State {
    fn event(
        state: &mut Self,
        surface_feedback: &feedback::WpColorManagementSurfaceFeedbackV1,
        event: feedback::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let feedback::Event::PreferredChanged { .. } = event {
            let fresh = surface_feedback.get_preferred(queue, ());

            if let Some(old) = state.model.color.preferred.replace(fresh) {
                old.destroy();
            }

            state.model.color.bt2020 = false;
            state.model.color.st2084 = false;
        }
    }
}

impl Dispatch<image::WpImageDescriptionV1, ()> for State {
    fn event(
        state: &mut Self,
        description: &image::WpImageDescriptionV1,
        event: image::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if state.model.color.preferred.as_ref() != Some(description) {
            return;
        }

        match event {
            image::Event::Ready { .. } => {
                description.get_information(queue, description.clone());
            }
            image::Event::Failed { .. } => state.apply_description(false),
            _ => {}
        }
    }
}

impl State {
    /// Tags the surface with the preferred description when `pq`, or clears a previous tag.
    fn apply_description(&mut self, pq: bool) {
        let surface = self.model.color.surface.as_ref().unwrap();

        if pq {
            surface.set_image_description(
                self.model.color.preferred.as_ref().unwrap(),
                manager::RenderIntent::Perceptual,
            );
        } else if self.model.color.pq {
            surface.unset_image_description();
        }

        self.dirty |= pq || self.model.color.pq;
        self.model.color.pq = pq;
    }
}

impl Dispatch<info::WpImageDescriptionInfoV1, image::WpImageDescriptionV1> for State {
    fn event(
        state: &mut Self,
        _: &info::WpImageDescriptionInfoV1,
        event: info::Event,
        description: &image::WpImageDescriptionV1,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if state.model.color.preferred.as_ref() != Some(description) {
            return;
        }

        match event {
            info::Event::PrimariesNamed { primaries } => {
                state.model.color.bt2020 = primaries == WEnum::Value(manager::Primaries::Bt2020);
            }
            info::Event::TfNamed { tf } => {
                state.model.color.st2084 = tf == WEnum::Value(manager::TransferFunction::St2084Pq);
            }
            info::Event::Done => {
                let is_pq = state.model.color.bt2020 && state.model.color.st2084;

                state.apply_description(is_pq);
            }
            _ => {}
        }
    }
}
