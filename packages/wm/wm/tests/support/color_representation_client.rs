use super::*;
use wayland_client::protocol::wl_shm;

#[expect(
    clippy::items_after_statements,
    reason = "quality backlog: move local items"
)]
pub(super) fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    use repr::{AlphaMode::*, Coefficients::*, Range::*};
    use std::os::fd::AsFd;
    use wayland_client::Proxy;

    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Probe>(&conn)?;
    let q = &queue.handle();
    let mut probe = Probe::default();
    let manager =
        globals.bind::<repr_manager::WpColorRepresentationManagerV1, _, _>(q, 1..=1, ())?;
    let comp = globals.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=1, ())?;
    let wl = comp.create_surface(q, ());
    let object = manager.get_surface(&wl, q, ());
    let surface_interface = repr::WpColorRepresentationSurfaceV1::interface().name;

    let (interface, code) = match mode {
        "color-repr-valid" => {
            queue.roundtrip(&mut probe)?;
            use repr_manager::Event::*;
            assert!(matches!(probe.representations.pop(), Some(Done)));
            assert_eq!(probe.representations.len(), 10);

            for alpha_mode in [PremultipliedElectrical, Straight] {
                assert!(probe.representations.iter().any(|e| matches!(e,
                    SupportedAlphaMode { alpha_mode: WEnum::Value(m) } if *m == alpha_mode)));
            }

            for coefficients in [Identity, Bt601, Bt709, Bt2020] {
                for range in [Full, Limited] {
                    assert!(probe.representations.iter().any(|e| matches!(e,
                        SupportedCoefficientsAndRanges { coefficients: WEnum::Value(c), range: WEnum::Value(r) }
                            if (*c, *r) == (coefficients, range))));
                }
            }

            let sub = globals.bind::<wl_subcompositor::WlSubcompositor, _, _>(q, 1..=1, ())?;
            let parent = comp.create_surface(q, ());
            let _role = sub.get_subsurface(&wl, &parent, q, ());
            let parent_repr = manager.get_surface(&parent, q, ());
            object.set_coefficients_and_range(Bt709, Limited);
            wl.commit();
            object.set_coefficients_and_range(Bt709, Full);
            parent_repr.set_alpha_mode(Straight);
            parent.commit();
            object.destroy();
            let replacement = manager.get_surface(&wl, q, ());
            wl.commit();
            parent.commit();
            replacement.set_coefficients_and_range(Bt601, Limited);
            queue.roundtrip(&mut probe)?;
            return Ok(());
        }
        "color-repr-invalid" => {
            object.set_coefficients_and_range(Fcc, Limited);
            (surface_interface, repr::Error::Coefficients as u32)
        }
        "color-repr-duplicate" => {
            manager.get_surface(&wl, q, ());
            (
                repr_manager::WpColorRepresentationManagerV1::interface().name,
                repr_manager::Error::SurfaceExists as u32,
            )
        }
        "color-repr-inert" => {
            wl.destroy();
            object.set_alpha_mode(Straight);
            (surface_interface, repr::Error::Inert as u32)
        }
        "color-repr-pixel-format" => {
            let shm = globals.bind::<wl_shm::WlShm, _, _>(q, 1..=1, ())?;
            let file = stilra_sys::memory::anonymous_file()?;
            file.set_len(4)?;
            let pool = shm.create_pool(file.as_fd(), 4, q, ());
            let buffer = pool.create_buffer(0, 1, 1, 4, wl_shm::Format::Xrgb8888, q, ());
            wl.attach(Some(&buffer), 0, 0);
            wl.commit();
            object.set_coefficients_and_range(Bt709, Limited);
            wl.commit();
            (surface_interface, repr::Error::PixelFormat as u32)
        }
        _ => unreachable!(),
    };

    assert!(queue.roundtrip(&mut probe).is_err());
    let error = conn.protocol_error().unwrap();
    assert_eq!(
        (error.object_interface.as_str(), error.code),
        (interface, code)
    );

    Ok(())
}
