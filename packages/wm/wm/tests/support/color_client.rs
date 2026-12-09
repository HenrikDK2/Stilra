use wayland_client::protocol::{wl_subcompositor, wl_subsurface};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop,
    globals::GlobalListContents,
    protocol::{wl_compositor, wl_output, wl_registry, wl_surface},
};

use wayland_protocols::wp::color_management::v1::client::{
    wp_color_management_output_v1 as output, wp_color_management_surface_feedback_v1 as feedback,
    wp_color_management_surface_v1 as surface, wp_color_manager_v1 as manager,
    wp_image_description_creator_params_v1 as params, wp_image_description_info_v1 as info,
    wp_image_description_v1 as image,
};

use wayland_protocols::wp::color_representation::v1::client::{
    wp_color_representation_manager_v1 as repr_manager, wp_color_representation_surface_v1 as repr,
};

#[derive(Default)]
struct Probe {
    configured: bool,
    shown: bool,
    representations: Vec<repr_manager::Event>,
    info: Vec<info::Event>,
    ids: Vec<u32>,
    changed: u32,
}
delegate_noop!(Probe: ignore repr::WpColorRepresentationSurfaceV1);
delegate_noop!(Probe: ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(Probe: ignore wl_subsurface::WlSubsurface);
impl Dispatch<repr_manager::WpColorRepresentationManagerV1, ()> for Probe {
    fn event(
        s: &mut Self,
        _: &repr_manager::WpColorRepresentationManagerV1,
        event: repr_manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.representations.push(event);
    }
}
delegate_noop!(Probe: ignore wl_output::WlOutput);
delegate_noop!(Probe: ignore wl_surface::WlSurface);
delegate_noop!(Probe: ignore wl_compositor::WlCompositor);
delegate_noop!(Probe: ignore manager::WpColorManagerV1);
impl Dispatch<output::WpColorManagementOutputV1, ()> for Probe {
    fn event(
        probe: &mut Self,
        _: &output::WpColorManagementOutputV1,
        _: output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        probe.changed += 1;
    }
}
delegate_noop!(Probe: ignore surface::WpColorManagementSurfaceV1);
delegate_noop!(Probe: ignore feedback::WpColorManagementSurfaceFeedbackV1);
delegate_noop!(Probe: ignore params::WpImageDescriptionCreatorParamsV1);
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Probe {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<image::WpImageDescriptionV1, ()> for Probe {
    fn event(
        s: &mut Self,
        _: &image::WpImageDescriptionV1,
        e: image::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let image::Event::Ready { identity } = e {
            s.ids.push(identity)
        } else {
            panic!("unexpected {e:?}")
        }
    }
}

impl Dispatch<info::WpImageDescriptionInfoV1, ()> for Probe {
    fn event(
        s: &mut Self,
        _: &info::WpImageDescriptionInfoV1,
        e: info::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.info.push(e);
    }
}

fn check_info(events: &[info::Event]) {
    use info::Event::*;
    let mut mask = 0;

    for event in events {
        let bit = match event {
            Primaries {
                r_x: 640000,
                r_y: 330000,
                g_x: 300000,
                g_y: 600000,
                b_x: 150000,
                b_y: 60000,
                w_x: 312700,
                w_y: 329000,
            } => 1,
            TargetPrimaries {
                r_x: 640000,
                r_y: 330000,
                g_x: 300000,
                g_y: 600000,
                b_x: 150000,
                b_y: 60000,
                w_x: 312700,
                w_y: 329000,
            } => 2,
            PrimariesNamed {
                primaries: WEnum::Value(manager::Primaries::Srgb),
            } => 4,
            TfNamed {
                tf: WEnum::Value(manager::TransferFunction::Gamma22),
            } => 8,
            Luminances {
                min_lum: 0,
                max_lum: 203,
                reference_lum: 203,
            } => 16,
            TargetLuminance {
                min_lum: 0,
                max_lum: 203,
            } => 32,
            Done => {
                assert_eq!(mask, 63);
                64
            }
            _ => panic!("unexpected {event:?}"),
        };

        assert_eq!(mask & bit, 0);
        mask |= bit;
    }

    assert_eq!(mask, 127);
}

#[expect(
    clippy::similar_names,
    reason = "quality backlog: distinguish local bindings"
)]
pub(super) fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    if mode.starts_with("color-repr-") {
        return representation::run(mode);
    }

    let (conn, globals, mut queue) = crate::harness::connect::<Probe>()?;
    let q = &queue.handle();
    let mut probe = Probe::default();
    let manager = globals.bind::<manager::WpColorManagerV1, _, _>(q, 1..=1, ())?;

    if let Some(client) = sibling(mode) {
        return client(mode, globals, queue, manager);
    }

    let creator = manager.create_parametric_creator(q, ());

    if mode == "color-invalid" {
        creator.set_mastering_luminance(10000, 1);
        assert!(queue.roundtrip(&mut probe).is_err());
        let error = conn.protocol_error().unwrap();
        assert_eq!(
            error.object_interface,
            "wp_image_description_creator_params_v1"
        );
        assert_eq!(error.code, params::Error::InvalidLuminance as u32);
        return Ok(());
    }

    let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=1, ())?;
    let wl = compositor.create_surface(q, ());
    let out = globals.bind::<wl_output::WlOutput, _, _>(q, 1..=2, ())?;
    let output = manager.get_output(&out, q, ()).get_image_description(q, ());
    let preferred = manager
        .get_surface_feedback(&wl, q, ())
        .get_preferred(q, ());
    queue.roundtrip(&mut probe)?;
    assert_eq!(probe.ids.len(), 2);
    assert_ne!(probe.ids[0], 0);
    assert_eq!(probe.ids[0], probe.ids[1]);

    for image in [preferred, output] {
        image.get_information(q, ());

        while !matches!(probe.info.last(), Some(info::Event::Done)) {
            queue.blocking_dispatch(&mut probe)?;
        }

        if mode == "color-hdr-output" {
            assert!(probe.info.iter().any(|e| matches!(
                e,
                info::Event::TfNamed {
                    tf: WEnum::Value(manager::TransferFunction::St2084Pq)
                }
            )));
            assert!(probe.info.iter().any(|e| matches!(
                e,
                info::Event::PrimariesNamed {
                    primaries: WEnum::Value(manager::Primaries::Bt2020)
                }
            )));
            assert!(probe.info.iter().any(|e| matches!(
                e,
                info::Event::Luminances {
                    min_lum: 100,
                    max_lum: 600,
                    reference_lum: 150
                }
            )));
        } else {
            check_info(&probe.info);
        }

        probe.info.clear();
    }

    if mode == "color-hdr-output" {
        return Ok(());
    }

    creator.set_tf_named(manager::TransferFunction::St2084Pq);
    creator.set_primaries_named(manager::Primaries::Bt2020);
    creator.set_mastering_display_primaries(
        680000, 320000, 265000, 690000, 150000, 60000, 312700, 329000,
    );
    creator.set_mastering_luminance(100, 1000);
    creator.set_max_cll(1000);
    creator.set_max_fall(400);
    let image = creator.create(q, ());
    queue.roundtrip(&mut probe)?;
    let managed = manager.get_surface(&wl, q, ());
    managed.set_image_description(&image, manager::RenderIntent::Perceptual);
    wl.commit();
    managed.unset_image_description();
    wl.commit();
    managed.set_image_description(&image, manager::RenderIntent::Perceptual);
    wl.commit();
    wl.commit();
    managed.destroy();
    wl.commit();
    let managed = manager.get_surface(&wl, q, ());
    managed.set_image_description(&image, manager::RenderIntent::Perceptual);
    image.destroy();
    wl.commit();
    queue.roundtrip(&mut probe)?;

    Ok(())
}

type Client = fn(
    &str,
    wayland_client::globals::GlobalList,
    wayland_client::EventQueue<Probe>,
    manager::WpColorManagerV1,
) -> Result<(), Box<dyn std::error::Error>>;

/// The client that owns `mode`, for modes with their own file.
fn sibling(mode: &str) -> Option<Client> {
    Some(match mode {
        "color-levels" => levels::levels,
        "color-preferred" => levels::preferred,
        _ if mode.starts_with("color-swatch-") => swatch::run,
        _ if mode.starts_with("color-patch-") => patch::run,
        _ => return None,
    })
}

#[path = "color_levels.rs"]
mod levels;
#[path = "color_patch.rs"]
mod patch;
#[path = "color_representation_client.rs"]
mod representation;
#[path = "color_swatch.rs"]
mod swatch;
