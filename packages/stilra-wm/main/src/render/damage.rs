//! Frame damage lives in `wm_core::damage`; a window's decoration is its outline.
pub use wm_core::damage::Damage;

use super::Rect;

impl wm_core::damage::Decorated for super::Surface {
    fn damage_decoration(&self, tile: Rect, damage: &mut Damage) {
        super::outline::Outline::for_surface(self, tile).damage_mark(damage, true);
    }
}

/// Damage behaviour of the surface.
pub(crate) trait DamageSurface {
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

impl DamageSurface for super::Surface {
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
            super::outline::Outline::for_surface(self, area)
                .damage_mark(dirty, self.decoration.indicator.handle);
        }

        self.decoration.tiled_outline = tiled_outline;
    }
}
