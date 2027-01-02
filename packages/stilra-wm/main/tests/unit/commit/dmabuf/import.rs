use wm_buffer::dmabuf::Image;
use wm_commit_pixels::dmabuf::import::DmabufImportSurfaceLocal as _;

use wm_state::State;

use std::io;

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

use wm_core::layout::Rect;

#[stilra_unit::test]
fn an_unavailable_host_copy_is_a_recoverable_placeholder() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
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
