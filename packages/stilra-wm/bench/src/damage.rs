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
