use crate::wl::{Scale, SurfaceDamage};
use stilra_ui::Rect;

pub fn buffer_damage(rect: Rect, scale: Scale) -> SurfaceDamage {
    damage(rect.scaled(scale))
}

pub(super) fn surface_damage(
    rect: Rect,
    logical: super::Size,
    physical: super::Size,
    scale: Scale,
) -> SurfaceDamage {
    damage(physical_rect(rect, logical, physical, scale))
}

pub(super) fn physical_rect(
    rect: Rect,
    logical: super::Size,
    physical: super::Size,
    scale: Scale,
) -> Rect {
    let mut band = rect.scaled(scale);
    if !rect.is_empty() {
        if rect.right() == logical.width as i32 {
            band.width = physical.width as i32 - band.x;
        }
        if rect.bottom() == logical.height as i32 {
            band.height = physical.height as i32 - band.y;
        }
    }
    band
}

fn damage(rect: Rect) -> SurfaceDamage {
    SurfaceDamage::Buffer {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}
