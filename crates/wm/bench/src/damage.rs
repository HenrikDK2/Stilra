//! Damage regions the benchmark surface reports per animated frame.
use crate::Result;
use std::env;

/// Region the animated frames change, from `WM_BENCH_DAMAGE`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DamageMode {
    /// Text lines for terminal content, the full scrolling area otherwise.
    Auto,
    Full,
    /// An 8x16 pixel cell in the top-left corner.
    Cell,
    /// A 16 pixel tall strip.
    Line,
    /// Half the width and half the height.
    Quarter,
}

impl DamageMode {
    pub(crate) fn from_env() -> Result<Self> {
        let name = env::var("WM_BENCH_DAMAGE").unwrap_or_else(|_| "auto".into());

        match name.as_str() {
            "auto" => Ok(Self::Auto),
            "full" => Ok(Self::Full),
            "cell" => Ok(Self::Cell),
            "line" => Ok(Self::Line),
            "25%" => Ok(Self::Quarter),
            _ => Err("invalid WM_BENCH_DAMAGE".into()),
        }
    }

    /// Size of the damaged region for a `width` x `height` surface.
    pub(crate) fn extent(self, (width, height): (i32, i32)) -> (i32, i32) {
        match self {
            Self::Cell => (width.min(CELL_WIDTH), height.min(TEXT_LINE_HEIGHT)),
            Self::Line => (width, height.min(TEXT_LINE_HEIGHT)),
            Self::Quarter => (1.max(width / 2), 1.max(height / 2)),
            Self::Auto | Self::Full => (width, height),
        }
    }
}

/// Rows the browser content keeps for its toolbar.
pub(crate) const BROWSER_TOOLBAR_HEIGHT: i32 = 36;
pub(crate) const TEXT_LINE_HEIGHT: i32 = 16;
const CELL_WIDTH: i32 = 8;
/// Rows of each text line that carry glyphs and are damaged in `Auto` mode.
pub(crate) const DAMAGED_LINE_ROWS: i32 = 13;
pub(crate) const SHADOW_WIDTH: i32 = 8;
