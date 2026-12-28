use crate::wl::{
    BufferedFrame, FrameTicket, Scale, SurfaceDamage,
    wayland_client::{Dispatch, protocol::wl_callback::WlCallback},
};
use stilra_ui::{Damage, Rect};

pub fn buffer_damage(rect: Rect, scale: Scale) -> SurfaceDamage {
    damage(rect.scaled(scale))
}

pub(super) fn surface_damage(
    rect: Rect,
    logical: super::Size,
    physical: super::Size,
    scale: Scale,
) -> SurfaceDamage {
    let full = Rect::new(0, 0, logical.width as i32, logical.height as i32);
    let rect = rect.intersection(full);

    if rect.is_empty() {
        return SurfaceDamage::None;
    }

    damage(physical_rect(rect, logical, physical, scale))
}

pub(super) fn present_damage<T, D>(
    slot: BufferedFrame<'_, T, D>,
    damage: Option<Damage>,
    logical: super::Size,
    physical: super::Size,
    scale: Scale,
) where
    D: Dispatch<WlCallback, FrameTicket> + 'static,
{
    match damage {
        Some(damage) => present(
            slot,
            damage
                .rects()
                .iter()
                .map(|&rect| surface_damage(rect, logical, physical, scale)),
        ),
        None => slot.present(SurfaceDamage::Full),
    }
}

pub(crate) fn present_local_damage<T, D>(
    slot: BufferedFrame<'_, T, D>,
    damage: Option<Damage>,
    region: Rect,
    scale: Scale,
) where
    D: Dispatch<WlCallback, FrameTicket> + 'static,
{
    match damage {
        Some(damage) => {
            let content = Rect::new(0, 0, region.width, region.height);
            present(
                slot,
                damage.rects().iter().filter_map(|&rect| {
                    let local = Rect {
                        x: rect.x - region.x,
                        y: rect.y - region.y,
                        ..rect
                    }
                    .intersection(content);

                    (!local.is_empty()).then(|| buffer_damage(local, scale))
                }),
            );
        }
        None => slot.present(SurfaceDamage::Full),
    }
}

fn present<T, D>(slot: BufferedFrame<'_, T, D>, regions: impl IntoIterator<Item = SurfaceDamage>)
where
    D: Dispatch<WlCallback, FrameTicket> + 'static,
{
    let mut pending = SurfaceDamage::None;

    for region in regions {
        if matches!(region, SurfaceDamage::None) {
            continue;
        }

        if !matches!(pending, SurfaceDamage::None) {
            slot.damage(pending);
        }

        pending = region;
    }

    slot.present(pending);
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

#[cfg(test)]
mod tests;
