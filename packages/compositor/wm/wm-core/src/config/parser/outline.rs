//! Border colors of `window` and `app` blocks.

use super::super::outline::OutlineOverrides;
use super::*;
use stilra_config::Color;

impl Block<'_> {
    /// Reads `outline-active` and `outline-inactive` from a window or app block.
    pub(super) fn outline(&self, errors: &mut Vec<Diagnostic>) -> OutlineOverrides {
        let mut outline = OutlineOverrides::default();

        if !matches!(self.kind, BlockKind::Window | BlockKind::App) {
            return outline;
        }

        for (&key, &value) in &self.fields {
            match key {
                "outline-active" => outline.active = color(value, errors),
                "outline-inactive" => outline.inactive = color(value, errors),
                _ => {}
            }
        }

        outline
    }
}

/// Parses `#rrggbb` or `#rrggbbaa` into straight RGBA bytes.
fn color(value: Word, errors: &mut Vec<Diagnostic>) -> Option<[u8; 4]> {
    match value.color("outline", Alpha::Optional) {
        Ok(color) => Some(Color::rgba(color).to_be_bytes()),
        Err(problem) => {
            errors.push(problem);
            None
        }
    }
}
