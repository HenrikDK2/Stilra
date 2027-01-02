//! Pointer sprite of HDR outputs. It never touches the SDR canvas or the light: after
//! captures copied the frame, DISPLAY blends it over the frame's SDR codes in signal
//! space and converts the blend through the frame transform (or over HDR content
//! code by code), as the CPU path does, so it looks as it does in SDR mode. Moving
//! the pointer damages the old and new sprite rectangles, and while a capture reads
//! the frame the sprite rectangle is damaged every frame, so ENCODE rewrites it
//! without the sprite before the copy.
use stilra_sys_vulkan_canvas::{Area, Shown};
use wm_core_api::layout::Rect;
use wm_core_api::sprite::sprite_rect;
use wm_gpu::area;
use wm_gpu::visible;
pub use wm_gpu_model::sprite::{Sprite, TEXTURE};
use wm_ops_base::idle::veil::IdleVeilState as _;
use wm_render::sprite::sdr_under;
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::State;

/// `WM_TEST_FRAMES_CURSOR`: while this path exists, HDR frame dumps include the pointer,
/// drawn by the GPU light pass, as on a plane-less KMS output.
pub fn frames_cursor() -> bool {
    #[cfg(feature = "testing")]
    if super::emulated::FRAMES_CURSOR.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }

    stilra_sys::test_var!("WM_TEST_FRAMES_CURSOR")
        .is_some_and(|path| std::path::Path::new(&path).exists())
}

/// Decides whether this frame's light pass draws the pointer and damages the
/// rectangles a moved, replaced or hidden sprite touches.
pub fn sync(sprite: &mut Sprite, state: &mut State, enabled: bool) {
    state.pointer.cursor.pass = enabled.then(|| {
        let (x, y) = state.pointer.hover.position;

        Rect::new(x as i32, y as i32, 1, 1)
    });
    let image = state.pointer.cursor.image();
    let now = state
        .pointer
        .cursor
        .pass
        .map(|pointer| sprite_rect(pointer, image).clip(state.drawn_area()));

    // Whole-frame damage (modeset, scene changes) covers the sprite itself; the
    // sprite redraws whenever it intersects damage, so only its own changes count.
    let changed = now != sprite.drawn
        || (now.is_some() && sprite.uploaded != Some(state.pointer.cursor.generation()));

    let redrawn = now.is_some() && state.capture.reads_frame() && !state.dirty.is_empty();

    if changed || redrawn {
        for rect in [sprite.drawn, now].into_iter().flatten() {
            state.dirty.add(rect);
        }
    }

    sprite.drawn = now;
}

/// The sprite's display-only draws inside each of `damage` (ENCODE rewrote those codes
/// without it): over the SDR frame darkened by `veil` in signal space, or over HDR
/// content code by code, as the CPU path blends it.
pub fn shown(state: &State, damage: &[Rect], veil: u8, out: &mut Vec<Shown>) {
    let Some(pointer) = state.pointer.cursor.pass else {
        return;
    };

    let sprite = sprite_rect(pointer, state.pointer.cursor.image());
    let over_codes = !sdr_under(state, sprite.clip(state.drawn_area()));

    for &damage in damage {
        let clip = sprite.clip(damage);

        if visible(clip) {
            out.push(Shown::Sprite {
                texture: TEXTURE,
                viewport: area(sprite),
                clip: area(clip),
                veil,
                over_codes,
            });
        }
    }
}

/// One display-only blit of the sprite.
pub struct SpriteBlit {
    pub texture: u32,
    pub viewport: Area,
    pub clip: Area,
}

impl From<SpriteBlit> for (u32, Area, Area) {
    fn from(blit: SpriteBlit) -> Self {
        (blit.texture, blit.viewport, blit.clip)
    }
}

/// The sprite's display-only blits on an SDR output, inside each damage rect: over the
/// shaded frame and unveiled, hidden on a blanked output, as dumb buffers drew it.
pub fn sdr_sprites(state: &State) -> Vec<SpriteBlit> {
    let Some(pointer) = state.pointer.cursor.pass else {
        return Vec::new();
    };

    if state.veil_areas(pointer).any(|(_, alpha)| alpha == 255) {
        return Vec::new();
    }

    let sprite = sprite_rect(pointer, state.pointer.cursor.image());
    let clips = state
        .dirty
        .iter()
        .map(|damage| sprite.clip(damage.clip(state.drawn_area())));

    clips
        .filter(|clip| visible(*clip))
        .map(|clip| SpriteBlit {
            texture: TEXTURE,
            viewport: area(sprite),
            clip: area(clip),
        })
        .collect()
}
