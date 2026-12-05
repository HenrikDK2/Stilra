//! PQ description for exported XR30 buffers on a color-managed host.
use super::*;
use wayland_client::globals::GlobalList;
use wayland_protocols::wp::color_management::v1::client::{
    wp_color_management_surface_v1 as surface, wp_color_manager_v1 as manager,
    wp_image_description_creator_params_v1 as params, wp_image_description_v1 as image,
};

#[derive(Default)]
pub(super) struct Capabilities {
    pub(super) pq_shm: Option<wl_shm::Format>,
    parametric: bool,
    pq: bool,
    bt2020: bool,
    ready: Option<bool>,
}

pub(super) struct Description {
    surface: Surface,
    pq: Pq,
}

pub(super) type Surface = surface::WpColorManagementSurfaceV1;

pub(super) struct Pq {
    manager: manager::WpColorManagerV1,
    image: image::WpImageDescriptionV1,
}

impl Pq {
    pub(super) fn probe(
        globals: &GlobalList,
        queue: &mut EventQueue<State>,
        state: &mut State,
    ) -> Result<Option<Self>> {
        let q = queue.handle();
        let Ok(manager) = globals.bind::<manager::WpColorManagerV1, _, _>(&q, 1..=1, ()) else {
            return Ok(None);
        };

        queue.roundtrip(state)?;
        let caps = &state.host.color;

        if !(caps.parametric && caps.pq && caps.bt2020) {
            manager.destroy();
            return Ok(None);
        }

        let params = manager.create_parametric_creator(&q, ());
        params.set_tf_named(manager::TransferFunction::St2084Pq);
        params.set_primaries_named(manager::Primaries::Bt2020);
        let image = params.create(&q, ());

        while state.host.color.ready.is_none() {
            queue.blocking_dispatch(state)?;
        }

        let pq = Self { manager, image };
        Ok((state.host.color.ready == Some(true)).then_some(pq))
    }

    pub(super) fn surface(
        &self,
        wl: &wl_surface::WlSurface,
        queue: &QueueHandle<State>,
    ) -> surface::WpColorManagementSurfaceV1 {
        self.manager.get_surface(wl, queue, ())
    }

    pub(super) fn apply(&self, surface: &surface::WpColorManagementSurfaceV1, pq: bool) {
        apply(surface, &self.image, pq);
    }
}

impl Drop for Pq {
    fn drop(&mut self) {
        self.image.destroy();
        self.manager.destroy();
    }
}

fn apply(
    surface: &surface::WpColorManagementSurfaceV1,
    image: &image::WpImageDescriptionV1,
    pq: bool,
) {
    if pq {
        surface.set_image_description(image, manager::RenderIntent::Perceptual);
    } else {
        surface.unset_image_description();
    }
}

impl Description {
    pub(super) fn create(
        globals: &GlobalList,
        wl: &wl_surface::WlSurface,
        queue: &mut EventQueue<State>,
        state: &mut State,
    ) -> Result<Option<Self>> {
        let Some(pq) = Pq::probe(globals, queue, state)? else {
            return Ok(None);
        };

        let surface = pq.surface(wl, &queue.handle());
        Ok(Some(Self { surface, pq }))
    }

    pub(super) fn apply(&self, pq: bool) {
        self.pq.apply(&self.surface, pq);
    }
}

impl Drop for Description {
    fn drop(&mut self) {
        self.surface.destroy();
    }
}

delegate_noop!(State: ignore params::WpImageDescriptionCreatorParamsV1);
delegate_noop!(State: ignore surface::WpColorManagementSurfaceV1);
events!(manager::WpColorManagerV1, (), |s, _o, event, _d, _q| {
    let caps = &mut s.host.color;

    match event {
        manager::Event::SupportedFeature {
            feature: WEnum::Value(manager::Feature::Parametric),
        } => caps.parametric = true,
        manager::Event::SupportedTfNamed {
            tf: WEnum::Value(manager::TransferFunction::St2084Pq),
        } => caps.pq = true,
        manager::Event::SupportedPrimariesNamed {
            primaries: WEnum::Value(manager::Primaries::Bt2020),
        } => caps.bt2020 = true,
        _ => {}
    }
});
events!(image::WpImageDescriptionV1, (), |s, _o, event, _d, _q| {
    s.host.color.ready = Some(matches!(event, image::Event::Ready { .. }));
});
