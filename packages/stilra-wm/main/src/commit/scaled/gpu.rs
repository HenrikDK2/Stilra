use super::Rect;
use super::fill_solid_rows;
use super::post_placement_error;
use crate::commit::color::ColorSurfaceOps as _;
use crate::commit::dmabuf::lease::DmabufLeaseStateOps as _;
use crate::commit::lazy::LazySurfaceOps as _;
use crate::commit::scaled::crop::ScaledCropSurfaceOps as _;
use crate::commit::scaled::texture::ScaledTextureSurfaceOps as _;
use crate::commit::viewport::Swapped;
use crate::gpu::Renderer;
use crate::render::corner_key::corner_key_supported;
use crate::render::corner_key::has_pixel_corners;
use crate::scale::resample::Source;
use crate::scale::resample::resample;
use crate::scale::surface::Placement;
use crate::state::PixelStorage;
use crate::state::State;
use crate::state::Surface;
use wm_buffer::dmabuf::Image;

use wayland_server::Resource;

/// `State` operations of this module.
pub(crate) trait ScaledGpuStateOps {
    /// Apply geometry to the sampled image, or restore pixels for CPU transforms.
    fn restore_dma_placement(&mut self, index: usize) -> bool;
}

impl ScaledGpuStateOps for State {
    fn restore_dma_placement(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let buffer = surface.dma.current.clone().expect("sampled dma-buf");
        let image = buffer.data::<Image>().expect("sampled dma-buf data");
        let size = (image.width, image.height);

        match surface.scaling.current.place(size, surface.scale) {
            Ok(placement)
                if crate::gpu::dmabuf::keeps_sampling(
                    &self.render.gpu,
                    surface,
                    &buffer,
                    placement,
                ) =>
            {
                let surface = &mut self.surfaces[index];
                surface.scaling.placement = (!placement.is_identity(size)).then_some(placement);
                surface.scaling.resample = false;
                surface.resize_sampled(placement.physical);
                surface.damage.clear();
                surface
                    .damage
                    .add(Rect::new(0, 0, placement.physical.0, placement.physical.1));

                if let Some(rect) = surface.rect {
                    self.dirty.add(rect);
                }
            }
            Ok(_) => self.import_lease(index, &buffer),
            Err(problem) => {
                post_placement_error(&surface.obj, surface.scaling.viewport.as_ref(), problem);
                return false;
            }
        }

        true
    }
}

/// `Surface` operations of this module.
pub(crate) trait ScaledGpuSurfaceOps {
    /// Keep geometry updated without eagerly mapping CPU fallback pixels while
    /// GPU-sampled in place; fallback paths allocate in `import_lease`/`import_cpu`.
    fn resize_sampled(&mut self, _: (i32, i32));

    fn project_sampled_damage(&mut self, placement: Placement);

    fn can_sample_native(&self, placement: Placement) -> bool;

    fn defer_resample(&mut self, gpu: &mut Renderer, placement: Placement);

    fn native_scaled_image(&self) -> Option<&Swapped>;

    fn physical_pixels(&self) -> &PixelStorage;

    fn materialize_scaled_pixels(&mut self);
}

impl ScaledGpuSurfaceOps for Surface {
    fn resize_sampled(&mut self, (width, height): (i32, i32)) {
        (self.image.w, self.image.h) = (width, height);

        if !self.image.pixels.is_empty() {
            self.image.pixels = PixelStorage::default();
        }

        self.image.solid_rows.clear();
    }

    fn project_sampled_damage(&mut self, placement: Placement) {
        let bounds = self.damage.iter().reduce(Rect::union);
        self.damage.clear();

        if let Some(rect) = bounds {
            // Include adjacent source texels used by the bilinear filter.
            let footprint = rect.inset_by(-1);
            self.damage.add(placement.physical_damage(footprint));
        }
    }

    fn can_sample_native(&self, placement: Placement) -> bool {
        // Firefox and GTK set the default sRGB description: that is no description.
        !self.image.ten_bit
            && self.image.hdr.is_none()
            && *self.current_color() == stilra_color::ColorDescription::default()
            && self.dma.current.is_none()
            && !placement.fractional()
            && placement.transform.is_normal()
            && placement.crop == (0, 0, self.image.w, self.image.h)
            && self.image.w > 0
            && self.image.h > 0
    }

    fn defer_resample(&mut self, gpu: &mut Renderer, placement: Placement) {
        let size = (self.image.w, self.image.h);
        gpu.core.upload_damage(self.id, size, &self.damage);
        self.damage.project(|rect| {
            // Linear filtering can change pixels just outside the damaged texels.
            placement.physical_damage(rect.inset_by(-1))
        });

        fill_solid_rows(self);
        let native = Swapped {
            pixels: std::mem::take(&mut self.image.pixels),
            width: size.0,
            height: size.1,
        };
        if let Some(parked) = self.scaling.other.as_deref_mut() {
            *parked = native;
        } else {
            self.scaling.other = Some(Box::new(native));
        }
        self.scaling.gpu_pixels = Some(Default::default());
        (self.image.w, self.image.h) = placement.physical;
        self.image.solid_rows.clear();

        // PERF: If the buffer-size GPU texture already holds all committed pixels
        // (no un-uploaded software damage) and no CPU reader requires retained pixels,
        // drop `scaling.other.pixels` immediately instead of parking 40+ MiB while
        // the surface is hidden on another workspace.
        let needs_cpu = !self.mapped
            || self.image.upload.lost
            || self.captured
            || self.image.solid_pixel.is_some()
            || self.held.is_some()
            || (self.image.alpha && has_pixel_corners(self) && !corner_key_supported(self));
        if !needs_cpu && gpu.takes_commits(self) {
            self.enter_lazy();
            self.drop_native_pixels();
        }
    }

    #[inline]
    fn native_scaled_image(&self) -> Option<&Swapped> {
        self.scaling.gpu_pixels.as_ref()?;
        self.scaling.other.as_deref()
    }

    fn physical_pixels(&self) -> &PixelStorage {
        // A textured-only surface has no pixels until `State::materialize_pixels`.
        if let Some(cache) = &self.scaling.gpu_pixels
            && let Some(native) = &self.scaling.other
            && self.image.pixels.is_empty()
            && !self.image.upload.lazy
        {
            return cache.get_or_init(|| {
                let source = Source {
                    pixels: &native.pixels,
                    width: native.width,
                    height: native.height,
                    ten_bit: false,
                };

                let placement = self.scaling.placement.as_ref().unwrap();
                let _scale = crate::profile::pixels::scaling(
                    self,
                    *placement,
                    4,
                    (native.width, native.height),
                );
                let (width, height) = placement.physical;
                let mut pixels = PixelStorage::new(width as usize * height as usize * 4);
                resample(&source, placement, &mut pixels, (0, 0, width, height));
                pixels
            });
        }

        &self.image.pixels
    }

    fn materialize_scaled_pixels(&mut self) {
        // A color conversion or a closing animation can replace the shown
        // pixels independently of the original retained for viewport changes.
        if let Some(region) = self.restore_row_crop() {
            self.image.pixels = PixelStorage::new(region.len());
            self.image
                .pixels
                .copy_from_slice(&self.scaling.other.as_ref().unwrap().pixels[region]);
        }

        if self.scaling.gpu_pixels.is_some() && self.image.pixels.is_empty() {
            self.physical_pixels();

            if let Some(pixels) = self
                .scaling
                .gpu_pixels
                .as_mut()
                .and_then(|cache| cache.take())
            {
                self.image.pixels = pixels;

                if self.image.alpha {
                    self.image.solid_rows.resize(self.image.h as usize, None);
                }
            }
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::commit::lazy::LazyStateOps as _;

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
        use stilra_sys_vulkan::vk::Area;
        use stilra_sys_vulkan::vk::Canvas;
        use stilra_sys_vulkan::vk::Device;
        use stilra_sys_vulkan::vk::QuadPipelines;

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
        let mut gpu = crate::gpu::Renderer::new(wm_gpu::Renderer::new(canvas));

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
