use super::{fill_solid_rows, physical_damage, post_placement_error};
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

impl State {
    /// Get buffer-size pixels when geometry can no longer sample in place.
    pub(super) fn restore_dma_placement(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let buffer = surface.dma.current.clone().expect("sampled dma-buf");
        let image = buffer.data::<Image>().expect("sampled dma-buf data");
        let size = (image.width, image.height);

        match surface.scaling.current.place(size, surface.scale) {
            Ok(placement) if placement.is_identity(size) => {}
            Ok(_) => self.import_lease(index, &buffer),
            Err(problem) => {
                post_placement_error(&surface.obj, surface.scaling.viewport.as_ref(), problem);
                return false;
            }
        }

        true
    }

    #[inline]
    pub(crate) fn materialize_visible_scaled_pixels(&mut self) {
        let _scale = stilra_trace::profile::span!("scale");

        for surface in &mut self.surfaces {
            if surface.rect.is_some() || surface.visual.is_some() {
                surface.materialize_scaled_pixels();
            }
        }
    }
}

impl Surface {
    pub(super) fn can_sample_native(&self, placement: Placement) -> bool {
        !self.ten_bit
            && self.hdr.is_none()
            && self.color.is_none()
            && self.dma.current.is_none()
            && placement.transform.is_normal()
            && placement.crop == (0, 0, self.image_w, self.image_h)
            && self.image_w > 0
            && self.image_h > 0
    }

    pub(super) fn defer_resample(&mut self, gpu: &mut Renderer, placement: Placement) {
        let size = (self.image_w, self.image_h);
        gpu.upload_damage(self.id, size, &self.damage);
        let areas: Vec<_> = self
            .damage
            .iter()
            .map(|rect| {
                // Linear filtering can change pixels just outside the damaged texels.
                let footprint = Rect::new(rect.x - 1, rect.y - 1, rect.w + 2, rect.h + 2);
                physical_damage(footprint, &placement)
            })
            .collect();

        fill_solid_rows(self);
        self.scaling.other = Some(Box::new(Swapped {
            pixels: std::mem::take(&mut self.pixels),
            width: size.0,
            height: size.1,
        }));
        self.scaling.gpu_pixels = Some(Default::default());
        (self.image_w, self.image_h) = placement.physical;
        self.solid_rows.clear();
        self.damage.clear();

        for (x, y, w, h) in areas {
            self.damage.add(Rect::new(x, y, w, h));
        }
    }

    pub(crate) fn native_scaled_image(&self) -> Option<&Swapped> {
        self.scaling.gpu_pixels.as_ref()?;
        self.scaling.other.as_deref()
    }

    pub(crate) fn physical_pixels(&self) -> &PixelStorage {
        if let Some(cache) = &self.scaling.gpu_pixels
            && let Some(native) = &self.scaling.other
            && self.pixels.is_empty()
        {
            return cache.get_or_init(|| {
                let source = Source {
                    pixels: &native.pixels,
                    width: native.width,
                    height: native.height,
                    ten_bit: false,
                };

                let placement = self.scaling.placement.as_ref().unwrap();
                let (width, height) = placement.physical;
                let mut pixels = PixelStorage::new(width as usize * height as usize * 4);
                resample(&source, placement, &mut pixels, (0, 0, width, height));
                pixels
            });
        }

        &self.pixels
    }

    pub(crate) fn materialize_scaled_pixels(&mut self) {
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
