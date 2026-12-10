//! Frame damage lives in `wm_core::damage`; a window's decoration is its outline.
pub use wm_core::damage::Damage;

use super::Rect;

impl wm_core::damage::Decorated for super::Surface {
    fn damage_decoration(&self, tile: Rect, damage: &mut Damage) {
        super::outline::Outline::for_surface(self, tile).damage_mark(damage, true);
    }
}
