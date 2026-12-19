use super::{MAX_SIDE, fill_solid_rows, post_placement_error};
use crate::{
    gpu::Renderer,
    handlers::{linux_dmabuf::Image, viewporter::Swapped},
    scale::{
        resample::{Source, resample},
        surface::Placement,
    },
    state::{PixelStorage, Rect, State, Surface},
};

use wayland_server::Resource;

impl Image {
    pub(crate) fn samples_placement(&self, placement: Placement) -> bool {
        let size = (self.width, self.height);
        let (x, y, width, height) = placement.crop;

        if size.0 > MAX_SIDE || size.1 > MAX_SIDE {
            return false;
        }

        placement.is_identity(size)
            || (matches!(&self.format, b"AR24" | b"XR24" | b"AB24" | b"XB24")
                && placement.transform.is_normal()
                && x >= 0
                && y >= 0
                && width > 0
                && height > 0
                && width <= size.0 - x
                && height <= size.1 - y
                && placement.physical.0 > 0
                && placement.physical.1 > 0)
    }
}

impl State {
    /// Apply geometry to the sampled image, or restore pixels for CPU transforms.
    pub(super) fn restore_dma_placement(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let buffer = surface.dma.current.clone().expect("sampled dma-buf");
        let image = buffer.data::<Image>().expect("sampled dma-buf data");
        let size = (image.width, image.height);

        match surface.scaling.current.place(size, surface.scale) {
            Ok(placement) if image.samples_placement(placement) => {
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

impl Surface {
    /// Keep geometry updated without eagerly mapping CPU fallback pixels while
    /// GPU-sampled in place; fallback paths allocate in `import_lease`/`import_cpu`.
    pub(crate) fn resize_sampled(&mut self, (width, height): (i32, i32)) {
        (self.image_w, self.image_h) = (width, height);

        if !self.pixels.is_empty() {
            self.pixels = PixelStorage::default();
        }

        self.solid_rows.clear();
    }

    pub(super) fn project_sampled_damage(&mut self, placement: Placement) {
        let bounds = self.damage.iter().reduce(Rect::union);
        self.damage.clear();

        if let Some(rect) = bounds {
            // Include adjacent source texels used by the bilinear filter.
            let footprint = rect.inset_by(-1);
            self.damage.add(placement.physical_damage(footprint));
        }
    }

    pub(super) fn can_sample_native(&self, placement: Placement) -> bool {
        // Firefox and GTK set the default sRGB description: that is no description.
        !self.ten_bit
            && self.hdr.is_none()
            && *self.current_color() == stilra_color::ColorDescription::default()
            && self.dma.current.is_none()
            && placement.transform.is_normal()
            && placement.crop == (0, 0, self.image_w, self.image_h)
            && self.image_w > 0
            && self.image_h > 0
    }

    pub(super) fn defer_resample(&mut self, gpu: &mut Renderer, placement: Placement) {
        let size = (self.image_w, self.image_h);
        gpu.core.upload_damage(self.id, size, &self.damage);
        self.damage.project(|rect| {
            // Linear filtering can change pixels just outside the damaged texels.
            placement.physical_damage(rect.inset_by(-1))
        });

        fill_solid_rows(self);
        let native = Swapped {
            pixels: std::mem::take(&mut self.pixels),
            width: size.0,
            height: size.1,
        };
        if let Some(parked) = self.scaling.other.as_deref_mut() {
            *parked = native;
        } else {
            self.scaling.other = Some(Box::new(native));
        }
        self.scaling.gpu_pixels = Some(Default::default());
        (self.image_w, self.image_h) = placement.physical;
        self.solid_rows.clear();
    }

    pub(crate) fn native_scaled_image(&self) -> Option<&Swapped> {
        self.scaling.gpu_pixels.as_ref()?;
        self.scaling.other.as_deref()
    }

    pub(crate) fn physical_pixels(&self) -> &PixelStorage {
        // A textured-only surface has no pixels until `State::materialize_pixels`.
        if let Some(cache) = &self.scaling.gpu_pixels
            && let Some(native) = &self.scaling.other
            && self.pixels.is_empty()
            && !self.lazy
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

        &self.pixels
    }

    pub(crate) fn materialize_scaled_pixels(&mut self) {
        // A color conversion or a closing animation can replace the shown
        // pixels independently of the original retained for viewport changes.
        if let Some(region) = self.restore_row_crop() {
            self.pixels = PixelStorage::new(region.len());
            self.pixels
                .copy_from_slice(&self.scaling.other.as_ref().unwrap().pixels[region]);
        }

        if self.scaling.gpu_pixels.is_some() && self.pixels.is_empty() {
            self.physical_pixels();

            if let Some(pixels) = self
                .scaling
                .gpu_pixels
                .as_mut()
                .and_then(|cache| cache.take())
            {
                self.pixels = pixels;

                if self.alpha {
                    self.solid_rows.resize(self.image_h as usize, None);
                }
            }
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn resize_sampled_drops_pixels_without_eager_allocation() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = &mut state.surfaces[1];
        surface.alpha = true;
        surface.pixels = PixelStorage::new(64 * 64 * 4);
        surface.solid_rows = vec![None; 64];

        surface.resize_sampled((128, 72));
        assert_eq!((surface.image_w, surface.image_h), (128, 72));
        assert!(surface.pixels.is_empty());
        assert_eq!(surface.pixels.backing_len(), 0);
        assert!(surface.solid_rows.is_empty());
    }
}
