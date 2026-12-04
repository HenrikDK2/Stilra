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

#[derive(Default)]
pub struct Color {
    surface: Option<managed::WpColorManagementSurfaceV1>,
    preferred: Option<image::WpImageDescriptionV1>,
    bt2020: bool,
    st2084: bool,
    pub pq: bool,
}

#[expect(
    clippy::similar_names,
    reason = "quality backlog: distinguish local bindings"
)]
pub fn configure_color(globals: &GlobalList, surface: &WlSurface, q: &QueueHandle<State>) -> Color {
    // TODO(HDR output): verify PQ patches on-panel once wm publishes the
    // active BT.2020/PQ output description through surface feedback.
    let Ok(manager) = globals.bind::<manager::WpColorManagerV1, _, _>(q, 1..=1, ()) else {
        return Color::default();
    };
    let managed = manager.get_surface(surface, q, ());
    let feedback = manager.get_surface_feedback(surface, q, ());
    let preferred = feedback.get_preferred(q, ());
    manager.destroy();
    Color {
        surface: Some(managed),
        preferred: Some(preferred),
        ..Color::default()
    }
}
delegate_noop!(State: ignore manager::WpColorManagerV1);
delegate_noop!(State: ignore managed::WpColorManagementSurfaceV1);

impl Dispatch<feedback::WpColorManagementSurfaceFeedbackV1, ()> for State {
    fn event(
        s: &mut Self,
        f: &feedback::WpColorManagementSurfaceFeedbackV1,
        e: feedback::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let feedback::Event::PreferredChanged { .. } = e {
            if let Some(old) = s.color.preferred.replace(f.get_preferred(q, ())) {
                old.destroy();
            }
            s.color.bt2020 = false;
            s.color.st2084 = false;
        }
    }
}

impl Dispatch<image::WpImageDescriptionV1, ()> for State {
    fn event(
        s: &mut Self,
        d: &image::WpImageDescriptionV1,
        e: image::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if s.color.preferred.as_ref() != Some(d) {
            return;
        }
        match e {
            image::Event::Ready { .. } => {
                d.get_information(q, d.clone());
            }
            image::Event::Failed { .. } => s.apply_description(false),
            _ => {}
        }
    }
}

impl State {
    fn apply_description(&mut self, pq: bool) {
        let surface = self.color.surface.as_ref().unwrap();
        if pq {
            surface.set_image_description(
                self.color.preferred.as_ref().unwrap(),
                manager::RenderIntent::Perceptual,
            );
        } else if self.color.pq {
            surface.unset_image_description();
        }
        self.dirty |= pq || self.color.pq;
        self.color.pq = pq;
    }
}

impl Dispatch<info::WpImageDescriptionInfoV1, image::WpImageDescriptionV1> for State {
    fn event(
        s: &mut Self,
        _: &info::WpImageDescriptionInfoV1,
        e: info::Event,
        d: &image::WpImageDescriptionV1,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if s.color.preferred.as_ref() != Some(d) {
            return;
        }
        match e {
            info::Event::PrimariesNamed { primaries } => {
                s.color.bt2020 = primaries == WEnum::Value(manager::Primaries::Bt2020)
            }
            info::Event::TfNamed { tf } => {
                s.color.st2084 = tf == WEnum::Value(manager::TransferFunction::St2084Pq)
            }
            info::Event::Done => s.apply_description(s.color.bt2020 && s.color.st2084),
            _ => {}
        }
    }
}
