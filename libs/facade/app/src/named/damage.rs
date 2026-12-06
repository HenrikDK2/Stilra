use crate::wl::{Scale, SurfaceDamage};
use stilra_ui::Rect;

pub(crate) fn buffer_damage(rect: Rect, scale: Scale) -> SurfaceDamage {
    let rect = rect.scaled(scale);
    SurfaceDamage::Buffer {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}
