//! A materialized downscale is a snapshot of the entire, untransformed
//! buffer at a different resolution. Protocol geometry stays in client units.
use crate::render::hdr_surface::shown::HdrShownState;
use crate::{
    commit::{
        lazy::{LazyStateOps as _, LazySurfaceOps as _},
        viewport::Swapped,
    },
    scale::surface::{Geometry, Invalid, Placement, WHOLE_BUFFER},
    state::{State, Surface},
};

/// `Surface` operations of this module.
pub(crate) trait ScaledSnapshotSurfaceOps {
    /// A geometry-only commit keeps the previous source. The first client
    /// attachment after a snapshot must replace even undamaged rows.
    fn retained_source(&mut self, changed: bool) -> Option<(i32, i32)>;

    fn place_source(&self, size: (i32, i32)) -> Result<Placement, Invalid>;

    /// Publish only once the upload to the physical target was submitted.
    fn adopt_snapshot_target(&mut self, placement: Placement);
}

impl ScaledSnapshotSurfaceOps for Surface {
    fn retained_source(&mut self, changed: bool) -> Option<(i32, i32)> {
        if !self.staged.buffer.is_preserved() {
            if self.scaling.downscale.snapshot_buffer.take().is_some() {
                self.damage.add(WHOLE_BUFFER);
            }
            return None;
        }
        if !changed {
            return None;
        }
        self.scaling
            .other
            .as_deref()
            .map(|image| (image.width, image.height))
            .or_else(|| {
                self.scaling
                    .downscale
                    .snapshot_buffer
                    .map(|_| (self.image.w, self.image.h))
            })
    }

    fn place_source(&self, size: (i32, i32)) -> Result<Placement, Invalid> {
        let geometry = self.scaling.current;
        let Some(buffer) = self.scaling.downscale.snapshot_buffer else {
            return geometry.place(size, self.scale);
        };

        // Validate against the client buffer first. Map the source rectangle
        // in oriented coordinates, preserving fractional coverage and the
        // logical destination independently of the snapshot's pixel dimensions.
        let original = geometry.place(buffer, self.scale)?;
        let source = geometry.source.map(|[x, y, w, h]| {
            let axis = |start: f64, length: f64, native: i32, pixels: i32| {
                let span = f64::from(pixels);
                let ratio = span / f64::from(native / geometry.buffer_scale.max(1));
                let start = (start * ratio).min(span);
                (start, (length * ratio).min(span - start))
            };
            let ((bw, bh), (sw, sh)) = if geometry.transform.swaps_axes() {
                ((buffer.1, buffer.0), (size.1, size.0))
            } else {
                (buffer, size)
            };
            let (x, w) = axis(x, w, bw, sw);
            let (y, h) = axis(y, h, bh, sh);
            [x, y, w, h]
        });
        Geometry {
            source,
            destination: Some(original.logical),
            transform: geometry.transform,
            buffer_scale: 1,
        }
        .place(size, self.scale)
    }
    fn adopt_snapshot_target(&mut self, placement: Placement) {
        self.scaling.downscale.snapshot_buffer = None;
        self.scaling.downscale.active = true;
        self.scaling.placement = Some(placement);
        self.scaling.other = Some(Box::new(Swapped {
            width: placement.crop.2,
            height: placement.crop.3,
            pixels: Default::default(),
        }));
        self.scaling.gpu_pixels = Some(Default::default());
        self.enter_lazy();
    }
}

/// `State` operations of this module.
pub(crate) trait ScaledSnapshotStateOps {
    /// A physical snapshot whose original, complete placement is unchanged
    /// can directly seed a render target for later native damage.
    fn snapshot_target(&self, surface: &Surface) -> Option<Placement>;
}

impl ScaledSnapshotStateOps for State {
    fn snapshot_target(&self, surface: &Surface) -> Option<Placement> {
        let buffer = surface.scaling.downscale.snapshot_buffer?;
        if surface.image.upload.lazy
            || surface.scaling.placement.is_some()
            || surface.scaling.other.is_some()
            || !surface.dma.idle()
            || surface.dma.active_copy.is_some()
            || !(surface.rect.is_some()
                || surface.visual.is_some()
                || self.render.anim.overview.visible())
            || self.overlay_shows(surface.id)
            || self.texture_gate_with_upload(surface, true) != 0
        {
            return None;
        }
        let placement = surface.scaling.current.place(buffer, surface.scale).ok()?;
        let (width, height) = placement.physical;
        (placement.transform.is_normal()
            && !placement.fractional()
            && placement.crop == (0, 0, buffer.0, buffer.1)
            && (surface.image.w, surface.image.h) == placement.physical
            && width < buffer.0
            && height < buffer.1
            && surface.image.pixels.len() == width as usize * height as usize * 4)
            .then_some(placement)
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::{
        commit::scaled::{
            ScaledStateOps as _, gpu::ScaledGpuSurfaceOps as _,
            snapshot::ScaledSnapshotSurfaceOps as _,
        },
        scale::surface::Transform,
        state::PixelStorage,
    };
    use wm_buffer::staged::Update;

    #[stilra_unit::test]
    fn hidden_downscale_recrops_retained_pixels_in_client_coordinates() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = &mut state.surfaces[1];
        surface.drag.role = true;
        surface.scaling.current.buffer_scale = 2;
        surface.scaling.downscale.snapshot_buffer = Some((32, 16));
        surface.image.w = 20;
        surface.image.h = 10;
        surface.image.pixels = PixelStorage::new(20 * 10 * 4);
        for row in surface.image.pixels.as_chunks_mut::<80>().0 {
            row[..40].fill(33);
            row[40..].fill(77);
        }
        for (transform, source, expected) in [
            (0, [16., 0., 16., 16.], 77),
            (0, [0., 0., 16., 16.], 33),
            (1, [0., 0., 16., 16.], 77),
        ] {
            let geometry = &mut state.surfaces[1].scaling.pending;
            geometry.buffer_scale = 1;
            geometry.source = Some(source);
            geometry.destination = Some((10, 10));
            geometry.transform = Transform(transform);
            assert!(state.begin_scaled_import(1));
            state.finish_scaled_import(1);
            let s = &state.surfaces[1];
            assert_eq!((s.image.w, s.image.h), (10, 10));
            assert!(s.physical_pixels().iter().all(|&b| b == expected));
        }
        let surface = &mut state.surfaces[1];
        surface.staged.buffer = Update::Clear;
        assert!(surface.retained_source(true).is_none());
        assert_eq!(surface.scaling.downscale.snapshot_buffer, None);
    }
}
