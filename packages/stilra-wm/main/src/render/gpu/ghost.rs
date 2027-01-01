//! Closing snapshots: texture ids, uploads and drawing.

use super::scene::{area, blit, border, solid, visible};
use crate::animation::Ghost;
use crate::render::animated::Placement;
use crate::state::State;
#[cfg(feature = "unit-tests")]
use crate::window_management::lifecycle::LifecycleState as _;
use std::io::Result;
use stilra_sys_vulkan::vk::{Paint, Uploads};
use wm_core::layout::Rect;

/// High bit of a closing snapshot texture id; surface ids count up from 1.
const GHOST_TEXTURE: u32 = 1 << 31;

/// Texture id of a closing snapshot, apart from every surface id.
pub(super) fn ghost_texture(id: u32) -> u32 {
    id | GHOST_TEXTURE
}

/// Whether texture `id` holds a closing snapshot still animating.
pub(super) fn ghost_shown(state: &State, id: u32) -> bool {
    state
        .render
        .anim
        .ghosts
        .iter()
        .any(|ghost| ghost_texture(ghost.snapshot) == id)
}

/// Uploads each new closing snapshot once; its pixels never change.
pub(super) fn upload_ghosts(state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
    for ghost in &state.render.anim.ghosts {
        let picture = ghost.picture();

        if ghost.textured || !picture.complete() || picture.solid.is_some() {
            continue;
        }

        let id = ghost_texture(ghost.snapshot);
        let width = picture.width as u32;
        let height = picture.height as u32;

        if uploads.texture(id, width, height, picture.alpha)? {
            let bounds = Rect::new(0, 0, picture.width, picture.height);
            uploads.write(id, area(bounds), picture.pixels, picture.solid_rows)?;
        }
    }

    Ok(())
}

/// Draws closing snapshot `ghost` at its latest animated rectangle.
pub(super) fn draw_ghost(frame: &mut Paint<'_>, ghost: &Ghost, damage: Rect) -> Result<()> {
    let Some(visual) = ghost.drawn else {
        return Ok(());
    };

    let picture = ghost.picture();
    let place = Placement::animated(&picture, visual);
    let clip = place.tile.clip(damage);

    if !visible(clip) {
        return Ok(());
    }

    border(frame, place.outline, clip, place.border)?;

    if !ghost.textured && !picture.complete() {
        return Ok(());
    }

    let opacity = ghost.opacity(place.opacity);

    if let Some(color) = picture.solid {
        solid(frame, &place, clip, color, opacity)
    } else {
        blit(frame, ghost_texture(ghost.snapshot), &place, clip, opacity)
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn remapping_during_close_keeps_both_snapshots() {
    use crate::state::PixelStorage;
    use std::rc::Rc;
    use stilra_sys_vulkan::vk::{Canvas, QuadPipelines};
    use wm_core::layout::Rect;
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    state.render.anim.configure(wm_core::config::Animations {
        enabled: true,
        ..Default::default()
    });

    for value in [31, 79] {
        let surface = &mut state.surfaces[1];
        surface.x.window = Some(77);
        surface.mapped = true;
        surface.rect = Some(Rect::new(0, 0, 24, 24));
        surface.image.w = 24;
        surface.image.h = 24;
        surface.image.pixels = PixelStorage::new(24 * 24 * 4);
        surface.image.pixels.fill(value);
        assert!(state.unmap_surface(1));
    }

    let ghosts = &state.render.anim.ghosts;
    assert_eq!(ghosts.len(), 2);
    assert_eq!(ghosts[0].id, ghosts[1].id);
    assert_ne!(ghosts[0].snapshot, ghosts[1].snapshot);
    for (ghost, value) in ghosts.iter().zip([31, 79]) {
        assert_eq!(ghost.picture().pixels.len(), 24 * 24 * 4);
        assert!(ghost.picture().pixels.iter().all(|&pixel| pixel == value));
    }

    let Ok(device) = stilra_sys_vulkan::vk::Device::open(0) else {
        eprintln!("no Vulkan device for close snapshot texture verification");
        return;
    };

    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, 24, 24).unwrap();
    let mut uploads = canvas.uploads().unwrap();
    upload_ghosts(&state, &mut uploads).unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();

    let ids = [0, 1].map(|index| ghost_texture(ghosts[index].snapshot));
    for (id, ghost) in ids.into_iter().zip(ghosts) {
        let pixels = ghost.picture().pixels;
        assert!(ghost_shown(&state, id));
        assert_eq!(
            &canvas.read_texture_pixels(id, pixels.len()).unwrap()[..],
            pixels
        );
        canvas.reap_completed().unwrap();
    }

    state.render.anim.ghosts.swap_remove(0);
    assert!(!ghost_shown(&state, ids[0]));
    assert!(ghost_shown(&state, ids[1]));
}
