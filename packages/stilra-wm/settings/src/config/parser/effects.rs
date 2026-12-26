//! Window effect settings shared by `window` and `app` blocks.

use super::super::app::Overrides;
use super::*;

impl Block<'_> {
    /// Reads opacity, frost, and blur from a window or app block.
    pub(super) fn effects(&self, errors: &mut Vec<Diagnostic>) -> Overrides {
        let mut effects = Overrides::default();

        if !matches!(self.kind, BlockKind::Window | BlockKind::App) {
            return effects;
        }

        for (&key, &value) in &self.fields {
            match key {
                "opacity" => effects.opacity = percentage(value, errors),
                "frost" => effects.frost = percentage(value, errors),
                "blur" => match value.text.parse() {
                    Ok(radius) => effects.blur = Some(radius),
                    Err(_) => errors.push(value.error("Enter a blur radius.", "0 through 65535")),
                },
                _ => {}
            }
        }

        effects
    }
}

/// Parses `0%` through `100%`.
fn percentage(value: Word, errors: &mut Vec<Diagnostic>) -> Option<u8> {
    let percent = value
        .text
        .strip_suffix('%')
        .and_then(|number| number.parse::<u8>().ok())
        .filter(|percent| *percent <= 100);
    if percent.is_none() {
        errors.push(value.error("Enter a percentage.", "0% through 100%"));
    }

    percent
}
