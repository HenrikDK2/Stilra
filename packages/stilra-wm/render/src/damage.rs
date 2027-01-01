//! What arranging a window damages.

use wm_core_api::{damage::Damage, layout::Rect};

/// Damage behaviour of the surface.
pub trait DamageSurface {
    /// Damages what arranging the window at `rect` changes: its area, its border and the mark of
    /// the focused window.
    fn damage_arrangement(
        &mut self,
        dirty: &mut Damage,
        rect: Option<Rect>,
        border: bool,
        active: bool,
        floating: bool,
    );
}

impl DamageSurface for wm_state::Surface {
    fn damage_arrangement(
        &mut self,
        dirty: &mut Damage,
        rect: Option<Rect>,
        border: bool,
        active: bool,
        floating: bool,
    ) {
        let tiled_outline = border && !floating;

        if rect != self.rect
            || self.decoration.border != border
            || self.decoration.tiled_outline != tiled_outline
        {
            for area in [self.rect, rect].into_iter().flatten() {
                dirty.window(self, area, area);
            }
        } else if active != self.active
            && border
            && let Some(area) = rect
        {
            // Handle mode keeps both outlines transparent across activation.
            // Style transitions separately invalidate each retargeted mark.
            wm_state::Outline::for_surface(self, area)
                .damage_mark(dirty, self.decoration.indicator.handle);
        }

        self.decoration.tiled_outline = tiled_outline;
    }
}
