//! The rail surface's scale: the compositor's preferred (fractional) scale, else the output's.

use super::*;
use crate::scale::ScaleTarget;
use stilra_wlclient::Size;

/// How a screen learns its scale.
#[derive(Default)]
pub(crate) struct ScaleTracking {
    /// Integer scale of the output, used until the compositor reports a preferred one.
    pub(crate) output: Scale,
    pub(crate) surface: Option<SurfaceScale>,
    /// Kept so popups can track their own scale.
    pub(crate) scaling: Scaling,
}

impl Screen {
    /// Follows the preferred scale of the new layer `surface` of screen `id`.
    pub(super) fn track_scale(
        &mut self,
        scaling: &Scaling,
        surface: &WlSurface,
        queue: &QueueHandle<State>,
        id: u32,
    ) {
        let surface_scale = SurfaceScale::new(scaling, surface, queue, ScaleTarget::Rail(id));
        surface_scale.set_fallback(self.tracking.output);

        self.tracking.scaling = scaling.clone();
        self.scale = surface_scale.scale();
        self.tracking.surface = Some(surface_scale);
    }

    /// The output's integer scale: what the surface uses until the compositor
    /// prefers a fractional one.
    pub fn set_output_scale(&mut self, factor: i32) {
        self.tracking.output = Scale::from_integer(factor);

        if let Some(scale) = &self.tracking.surface {
            scale.set_fallback(self.tracking.output);
        }

        self.sync_scale();
    }

    /// Adopts the surface's current scale; a change drops the popup and every
    /// buffer, so the next paint redraws at the new size. Returns whether it changed.
    pub fn sync_scale(&mut self) -> bool {
        let scale = self
            .tracking
            .surface
            .as_ref()
            .map_or(self.tracking.output, SurfaceScale::scale);

        if scale == self.scale {
            return false;
        }

        self.scale = scale;
        self.popup.take();
        self.reset();

        true
    }

    /// Buffer width and height in pixels at the current scale.
    pub(super) fn buffer_dimensions(&self) -> Result<(usize, usize)> {
        let (width, height) = self.logical;
        let width = usize::try_from(self.scale.physical(width as i32));
        let height = usize::try_from(self.scale.physical(height as i32));

        Ok((
            width.map_err(|_| "panel too wide")?,
            height.map_err(|_| "panel too tall")?,
        ))
    }

    /// Tells the surface its logical size, before a commit with a buffer at `self.scale`.
    pub(crate) fn place_buffer(&self, surface: &WlSurface, logical: Size) {
        match &self.tracking.surface {
            Some(scale) => scale.place(surface, logical),
            None if surface.version() >= 3 => surface.set_buffer_scale(self.scale.ceil()),
            None => (),
        }
    }
}
