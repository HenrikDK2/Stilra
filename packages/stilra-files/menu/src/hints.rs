//! Shortcut labels belong to the keymap in effect when the popup was measured.

use crate::{
    bindings::{Action, Binding},
    commands::Choice,
};

// Context-specific commands can share a keyboard hint without sharing dispatch.
const HINTS: &[(&[Choice<'_>], Action)] = &[
    (
        &[Choice::Open, Choice::Run, Choice::DefaultApplication],
        Action::Open,
    ),
    (&[Choice::Cut], Action::Cut),
    (&[Choice::Copy], Action::Copy),
    (&[Choice::Paste, Choice::PasteInto], Action::Paste),
    (&[Choice::Rename, Choice::RenameBookmark], Action::Rename),
    (&[Choice::Trash], Action::Trash),
    (&[Choice::Delete], Action::Delete),
    (
        &[Choice::Properties, Choice::DeviceProperties],
        Action::Properties,
    ),
    (&[Choice::NewFolder], Action::NewFolder),
    (&[Choice::Terminal], Action::Terminal),
    (&[Choice::NewWindow], Action::NewWindow),
    (&[Choice::Hidden], Action::Hidden),
];

pub struct Hints(Vec<Option<String>>);

impl Hints {
    pub fn new(bindings: &[(Binding, Option<Action>)]) -> Self {
        Self(
            HINTS
                .iter()
                .map(|(_, action)| action.shortcut(bindings))
                .collect(),
        )
    }

    pub fn get(&self, choice: Choice<'_>) -> &str {
        if choice == Choice::ExtractTrash {
            return "Shift";
        }
        HINTS
            .iter()
            .position(|(choices, _)| choices.contains(&choice))
            .and_then(|index| self.0[index].as_deref())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn key(name: &str) -> Binding {
        Binding::parse(name).unwrap()
    }

    #[test]
    fn hints_only_offer_effective_chords() {
        let overrides = [
            (key("F5"), None),
            (key("F6"), Some(Action::Copy)),
            (key("Ctrl+C"), None),
            (key("F6"), Some(Action::Rename)),
        ];
        assert_eq!(
            Action::Reload.shortcut(&overrides).as_deref(),
            Some("Ctrl+R")
        );
        assert_eq!(Action::Focus.shortcut(&overrides).as_deref(), Some("Tab"));
        assert_eq!(Action::Copy.shortcut(&overrides), None);
        let hints = Hints::new(&overrides);
        assert_eq!(hints.get(Choice::RenameBookmark), "F6");
        assert_eq!(hints.get(Choice::Rename), "F6");
        assert_eq!(hints.get(Choice::Copy), "");
        assert_eq!(hints.get(Choice::RemoveBookmark), "");
    }

    #[test]
    fn remapped_shortcuts_round_trip_without_parsing_row_labels() {
        for name in [
            "Super+Del",
            "Shift+F35",
            "Ctrl+Alt+Shift+PageUp",
            "plus",
            "minus",
            "Ctrl+Z",
        ] {
            let binding = key(name);
            let hints = Hints::new(&[(binding, Some(Action::Delete))]);
            let label = "Delete    permanently";
            let row =
                Choice::Delete.decorate(stilra_app::ui::widgets::MenuItem::Disabled(label), &hints);
            assert!(!row.enabled);
            assert_eq!(row.label, label);
            assert!(key(row.shortcut) == binding);
        }
    }
}
