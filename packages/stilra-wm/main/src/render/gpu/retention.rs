//! Lives in `wm_gpu_scene`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
use super::{cursor, ghost, overview};
#[cfg(feature = "unit-tests")]
use crate::state::{State, Surface};
#[cfg(feature = "unit-tests")]
use stilra_sys_vulkan::vk::Canvas;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::scaled::downscale::ScaledDownscaleStateOps as _;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::scaled::texture::ScaledTextureSurfaceOps as _;
pub(crate) use wm_gpu_scene::retention::*;

#[cfg(feature = "unit-tests")]
mod tests;

#[cfg(feature = "unit-tests")]
mod dma_tests {
    use super::*;
    use crate::state::PixelStorage;
    use std::os::fd::AsFd;
    use std::rc::Rc;
    use stilra_sys_vulkan::vk::external::{ImageSize, Plane};
    use stilra_sys_vulkan::vk::{Area, Device, DmabufDraw, Format, QuadPipelines, WriteFence};
    use wayland_server::protocol::wl_buffer::WlBuffer;
    use wm_buffer::dmabuf::Image;
    use wm_core::layout::Rect;

    fn dmabuf_buffer(
        display: &wayland_server::Display<State>,
        client: &wayland_server::Client,
        inverted: bool,
    ) -> WlBuffer {
        let mut image = Image::unmapped_for_test();
        image.inverted = inverted;
        client
            .create_resource::<WlBuffer, _, State>(&display.handle(), 1, image)
            .unwrap()
    }

    #[stilra_unit::test]
    fn active_dmabuf_drops_redundant_ordinary_texture_slot() {
        let Ok(device) = Device::open(0) else {
            return eprintln!("skipped: no Vulkan device");
        };
        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let Ok(mut producer) = Canvas::new(graphics.clone(), 8, 4) else {
            return;
        };
        if producer.make_scanout(Format::AR24, Some(&[0]), 1).is_err() {
            return eprintln!("skipped: scanout export unavailable");
        }
        let mut paint = producer.begin().unwrap();
        paint
            .overwrite(
                Area {
                    x: 0,
                    y: 0,
                    width: 8,
                    height: 4,
                },
                [0.2, 0.4, 0.6, 1.0],
            )
            .unwrap();
        drop(paint.submit().unwrap());
        producer.reap_completed().unwrap();
        let source = producer.export(0).unwrap();
        let mut canvas = Canvas::new(graphics, 8, 4).unwrap();
        let planes: Vec<_> = source
            .planes
            .iter()
            .map(|&(offset, stride)| Plane {
                fd: source.fd.as_fd(),
                offset: offset.into(),
                stride,
            })
            .collect();
        let Ok(dmabuf_tex) = canvas.import_dmabuf(
            ImageSize {
                width: 8,
                height: 4,
            },
            Format::AR24,
            source.modifier,
            &planes,
            None,
        ) else {
            return eprintln!("skipped: dma-buf import unavailable");
        };

        let (display, mut state, _client) = crate::backend::kms::cursor_state();
        let id = state.surfaces[1].id;
        let client = state.surfaces[1].obj.client().unwrap();

        let surface = &mut state.surfaces[1];
        surface.mapped = true;
        surface.rect = None;
        surface.visual = None;
        surface.image.w = 8;
        surface.image.h = 4;
        surface.image.pixels = PixelStorage::new(8 * 4 * 4);
        surface.dma.current = Some(dmabuf_buffer(&display, &client, false));

        // Before Vulkan samples the dma-buf directly, copier/fallback keeps the texture.
        let holds = super::super::shm_holds::Holds::default();
        let mut retention = Retention::default();
        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(true));

        // Once Uploads::dmabuf binds the dma-buf directly at `id`, ordinary texture is redundant.
        {
            let mut uploads = canvas.uploads().unwrap();
            uploads
                .dmabuf(
                    id,
                    &dmabuf_tex,
                    DmabufDraw {
                        alpha: false,
                        signal_gain: 1.0,
                        writes: WriteFence::Implicit,
                        crop: None,
                        linear: false,
                    },
                )
                .unwrap();
            drop(uploads.paint().unwrap().submit().unwrap());
        }
        canvas.reap_completed().unwrap();
        assert!(canvas.dmabuf_sampled(id));

        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(false));

        // Visible surfaces actively sampled via dma-buf also drop redundant ordinary slots.
        state.surfaces[1].rect = Some(Rect::new(0, 0, 8, 4));
        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(false));

        // Inverted dmabufs use the copier path and must keep their ordinary texture.
        state.surfaces[1].dma.current = Some(dmabuf_buffer(&display, &client, true));
        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(true));

        // Resampled dmabufs keep their downscale target.
        state.surfaces[1].dma.current = Some(dmabuf_buffer(&display, &client, false));
        state.surfaces[1].scaling.resample = true;
        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(true));
    }
}
