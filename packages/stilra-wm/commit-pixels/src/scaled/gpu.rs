use super::{Rect, fill_solid_rows, post_placement_error};
use crate::corner_key::{corner_key_supported, has_pixel_corners};
use crate::dmabuf::lease::DmabufLeaseStateOps as _;
use crate::lazy::LazySurfaceOps as _;
use crate::scaled::{crop::ScaledCropSurfaceOps as _, texture::ScaledTextureSurfaceOps as _};
use wm_buffer::dmabuf::Image;
use wm_commit::color::ColorSurfaceOps as _;
use wm_commit::viewport::Swapped;
use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;
use wm_commit_intake::lazy_renderer::GpuLazyRenderer;
use wm_core_api::pixels::PixelStorage;
use wm_ops_base::pixels::PhysicalPixels as _;
use wm_output::scale::surface::Placement;
use wm_state::GpuRenderer as Renderer;
use wm_state::{State, Surface};

use wayland_server::Resource;

/// `State` operations of this module.
pub trait ScaledGpuStateOps {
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
                if wm_commit_dmabuf::sampled_mode::keeps_sampling(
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
pub trait ScaledGpuSurfaceOps {
    /// Keep geometry updated without eagerly mapping CPU fallback pixels while
    /// GPU-sampled in place; fallback paths allocate in `import_lease`/`import_cpu`.
    fn project_sampled_damage(&mut self, placement: Placement);

    fn can_sample_native(&self, placement: Placement) -> bool;

    fn defer_resample(&mut self, gpu: &mut Renderer, placement: Placement);

    fn materialize_scaled_pixels(&mut self);
}

impl ScaledGpuSurfaceOps for Surface {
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

    fn materialize_scaled_pixels(&mut self) {
        // A color conversion or a closing animation can replace the shown
        // pixels independently of the original retained for viewport changes.
        if let Some(region) = self.restore_row_crop() {
            let other = self.scaling.other.as_ref();
            let other = other.expect("a row crop has the kept original");
            self.image.pixels = PixelStorage::new(region.len());
            self.image.pixels.copy_from_slice(&other.pixels[region]);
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
