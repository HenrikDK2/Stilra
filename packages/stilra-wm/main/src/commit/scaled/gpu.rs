//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use super::Rect;
#[cfg(feature = "unit-tests")]
use crate::{
    commit::scaled::texture::ScaledTextureSurfaceOps as _, scale::surface::Placement,
    state::PixelStorage,
};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::scaled::gpu::ScaledGpuSurfaceOps;
#[cfg(feature = "unit-tests")]
#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::commit::lazy::LazyStateOps as _;
    use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;

    #[stilra_unit::test]
    fn resize_sampled_drops_pixels_without_eager_allocation() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = &mut state.surfaces[1];
        surface.image.alpha = true;
        surface.image.pixels = PixelStorage::new(64 * 64 * 4);
        surface.image.solid_rows = vec![None; 64];

        surface.resize_sampled((128, 72));
        assert_eq!((surface.image.w, surface.image.h), (128, 72));
        assert!(surface.image.pixels.is_empty());
        assert_eq!(surface.image.pixels.backing_len(), 0);
        assert!(surface.image.solid_rows.is_empty());
    }

    #[stilra_unit::test]
    fn hidden_uploaded_scaled_surface_drops_native_pixels_while_pending_damage_keeps_them() {
        use std::rc::Rc;
        use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

        let Ok(device) = Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };
        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let mut canvas = Canvas::new(graphics, 128, 128).unwrap();

        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let id = state.surfaces[1].id;
        let native_bytes = 64 * 64 * 4;
        let pixels = vec![0x55u8; native_bytes];
        let mut uploads = canvas.uploads().unwrap();
        uploads.linear_texture(id, 64, 64, false).unwrap();
        uploads
            .write(
                id,
                Area {
                    x: 0,
                    y: 0,
                    width: 64,
                    height: 64,
                },
                &pixels,
                &[],
            )
            .unwrap();
        drop(uploads.paint().unwrap().submit().unwrap());
        canvas.reap_completed().unwrap();
        let mut gpu = wm_state::GpuRenderer::new(wm_gpu::Renderer::new(canvas));

        let placement = Placement {
            subpixels: [0; 4],
            crop: (0, 0, 64, 64),
            logical: (64, 64),
            physical: (96, 96),
            transform: Default::default(),
        };

        let surface = &mut state.surfaces[1];
        surface.mapped = true;
        surface.rect = None;
        surface.visual = None;
        surface.image.alpha = false;
        surface.image.upload.lazy = false;
        surface.image.w = 64;
        surface.image.h = 64;
        surface.image.pixels = PixelStorage::new(native_bytes);
        surface.scaling.placement = Some(placement);

        // With un-uploaded software damage, defer_resample and release_uploaded_pixels
        // must keep scaling.other.pixels intact.
        surface.damage.clear();
        surface.damage.add(Rect::new(0, 0, 64, 64));
        surface.defer_resample(&mut gpu, placement);
        assert!(
            state.surfaces[1].native_pixels_held(),
            "un-uploaded software damage must keep scaling.other.pixels"
        );
        state.release_uploaded_pixels(&gpu);
        assert!(
            state.surfaces[1].native_pixels_held(),
            "release_uploaded_pixels must not drop pixels while software damage is pending"
        );

        // Once the GPU texture has no pending software damage, even a hidden scaled
        // surface drops scaling.other.pixels to 0 B.
        gpu.core.damage.clear();
        state.release_uploaded_pixels(&gpu);
        let surface = &state.surfaces[1];
        assert!(surface.image.upload.lazy);
        let parked = surface.scaling.other.as_deref().unwrap();
        assert!(parked.pixels.is_empty());
        assert_eq!(parked.pixels.backing_len(), 0);
    }
}
