//! Damage regions the benchmark surface reports per animated frame.
use crate::Result;
use std::env;

/// Region the animated frames change, from `WM_BENCH_DAMAGE`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DamageMode {
    /// Text lines for terminal content, the full scrolling area otherwise.
    Auto,
    Full,
}

impl DamageMode {
    pub(crate) fn from_env() -> Result<Self> {
        let name = env::var("WM_BENCH_DAMAGE").unwrap_or_else(|_| "auto".into());

        match name.as_str() {
            "auto" => Ok(Self::Auto),
            "full" => Ok(Self::Full),
            _ => Err("invalid WM_BENCH_DAMAGE".into()),
        }
    }

    /// Whether every commit damages the whole surface, whatever changed.
    pub(crate) fn claims_all(self) -> bool {
        self == Self::Full
    }
}

/// Rows the browser content keeps for its toolbar.
pub(crate) const BROWSER_TOOLBAR_HEIGHT: i32 = 36;
pub(crate) const TEXT_LINE_HEIGHT: i32 = 16;
/// Rows of each text line that carry glyphs and are damaged in `Auto` mode.
pub(crate) const DAMAGED_LINE_ROWS: i32 = 13;
pub(crate) const SHADOW_WIDTH: i32 = 8;

/// wl_surface.damage takes logical coordinates. Round both edges outwards
/// so the last partially changed pixel row also gets repainted.
pub(super) fn logical_span(start: i32, pixels: i32, scale: i32) -> (i32, i32) {
    let first = start / scale;
    let end = (start + pixels + scale - 1) / scale;

    (first, if pixels == 0 { 0 } else { end - first })
}

#[test]
fn scaled_damage_repaints_every_changed_row() {
    let toolbar = BROWSER_TOOLBAR_HEIGHT;
    let glyph = DAMAGED_LINE_ROWS;
    assert_eq!(logical_span(toolbar, 240 - toolbar, 2), (18, 102));
    assert_eq!(logical_span(TEXT_LINE_HEIGHT, glyph, 2), (8, 7));

    for scale in 1..=4 {
        for (start, rows) in [(toolbar, 240 - toolbar), (16, glyph), (3, 5), (0, 240)] {
            let (first, count) = logical_span(start, rows, scale);
            let changed = start..start + rows;
            let updated = |y| u8::from(changed.contains(&y));
            let repaint = first * scale..(first + count) * scale;
            let mut partial = [0; 240];

            for y in repaint {
                partial[y as usize] = updated(y);
            }

            assert_eq!(partial, std::array::from_fn(|y| updated(y as i32)));
        }
    }
}
