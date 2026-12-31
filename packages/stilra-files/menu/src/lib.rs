//! Context menu rows, commands, shortcut hints, custom actions, and keybindings.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod bindings;
pub mod commands;
pub mod custom;
pub mod hints;
pub mod kinds;
pub mod layout;
pub mod open_with;
pub mod rows;

pub use custom::Custom;
pub use kinds::{Command, MenuKind};
pub use layout::Layout;

use std::{path::PathBuf, sync::Arc};

use files_ops::apps::Choices;
use stilra_app::ui::widgets::MenuItem;

pub struct MenuData {
    pub kind: MenuKind,
    pub target: Option<PathBuf>,
    pub choices: Option<Arc<Choices>>,
    pub default_label: String,
    pub editor_label: String,
    pub paste: bool,
    pub removal: [MenuItem<'static>; 2],
    pub hints: hints::Hints,
    pub compress: Option<bool>,
    pub flash: bool,
    pub layout: Option<Vec<commands::Choice<'static>>>,
    pub actions: Vec<Custom>,
}

pub struct PendingMenu {
    pub token: u64,
    pub generation: u64,
    pub kind: MenuKind,
    pub at: (i32, i32),
    /// Serial of the press that asked for the menu; the popup grab needs it after the lookup.
    pub serial: u32,
}

impl MenuData {
    pub fn popup_size(
        &self,
        text: &mut stilra_app::ui::Text,
        scale: stilra_app::ui::Scale,
        view_size: stilra_app::Size,
        hidden: bool,
    ) -> stilra_app::Size {
        use stilra_app::{Size, ui::widgets::Menu};

        if matches!(self.kind, MenuKind::OpenWith) {
            let applications = self.choices.as_ref().map_or(0, |choices| choices.all.len());
            let rows = applications.clamp(1, 8) + 2;
            let height = Menu::default().content_height(rows) + 2 * Menu::POPUP_ROW_INSET;
            return Size::new(336, height as u32);
        }

        let declaration = self.declaration(hidden);
        let rows = declaration.rows();
        let (width, height) = Menu::popup_size(text, scale, rows.len(), |index| rows.at(index).1);
        let leading = (0..rows.len()).any(|index| rows.at(index).1.icon.is_some());
        let floor = self.kind.popup_floor(text, scale, leading);

        Size::new(
            self.kind.popup_width(width, floor, view_size.width),
            height.min(view_size.height.max(160) as i32) as u32,
        )
    }

    pub fn declaration(&self, hidden: bool) -> rows::Declaration<'_> {
        rows::Declaration {
            kind: self.kind,
            removal: self.removal,
            hints: &self.hints,
            compress: self.compress,
            flash: self.flash,
            layout: self.layout.as_deref(),
            actions: &self.actions,
            choices: self.choices.as_deref(),
            default_label: &self.default_label,
            editor_label: &self.editor_label,
            paste: self.paste,
            hidden,
        }
    }
}
