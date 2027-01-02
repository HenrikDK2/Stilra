//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use super::Image;
#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use std::io;
#[cfg(feature = "unit-tests")]
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::dmabuf::import::DmabufImportSurfaceOps;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn an_unavailable_host_copy_is_a_recoverable_placeholder() {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    let buffer = surface
        .obj
        .client()
        .unwrap()
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, Image::unmapped_for_test())
        .unwrap();
    surface.dma.current = Some(buffer.clone());
    let image = buffer.data::<Image>().unwrap();
    let size = (image.width, image.height);
    let full = Rect::new(0, 0, size.0, size.1);
    let pixels = [17, 43, 109, 255].repeat((size.0 * size.1) as usize);

    for missing in [Ok(None), Err(io::Error::other("host fence failed"))] {
        surface.damage.clear();
        surface.damage.add(Rect::new(0, 0, 1, 1));
        assert!(surface.import_cpu_readback(image, size, true, true, missing));
        assert!(surface.dma.placeholder());
        assert!(surface.dma.recovery_pending());
        assert_eq!(surface.damage.iter().collect::<Vec<_>>(), [full]);

        assert!(surface.import_cpu_readback(
            image,
            size,
            false,
            true,
            Ok(Some((&pixels, image.stride)))
        ));
        assert!(!surface.dma.placeholder());
        assert!(!surface.dma.recovery_pending());
        assert_eq!(&surface.image.pixels[..], &pixels);
    }
}

#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::dmabuf::import::DmabufImportStateOps;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::dmabuf::import::DmabufImportSurfaceLocal as _;
