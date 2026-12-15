//! One set of bounds for painting, damage, pointer targets and the format menu.
use super::{ArchiveFormat, CompressEdit, Operations};
use crate::app::layout::Layout;
use stilra_app::ui::{
    Rect,
    widgets::{Dropdown, Modal},
};

const SUFFIX: i32 = 96;
const FIELD: i32 = 32;
const NAME_TOP: i32 = Modal::BODY_LINE + 12 + 24;
const CHECK_TOP: i32 = NAME_TOP + FIELD + 24;
const CONTENT: i32 = CHECK_TOP + 28;
const PASSWORD_TOP: i32 = CONTENT + 8 + 24;
const ENCRYPTED: i32 = PASSWORD_TOP + FIELD + 32;

/// Row positions shared by painting and hit testing.
pub(super) struct Geometry {
    pub modal: Modal,
    pub name: Rect,
    pub suffix: Rect,
    pub encrypt: Rect,
    pub password: Rect,
    pub confirm: Rect,
    pub note: Rect,
    /// Cancel, then the trailing primary Compress.
    pub actions: [Rect; 2],
    window: Rect,
}

impl Operations {
    pub(in crate::app::ops_ui) fn compress_drag_area(
        &self,
        layout: Layout,
    ) -> Option<(Rect, Rect)> {
        let edit = self.compress.as_ref()?;
        let card = Geometry::new(layout, edit).modal.bounds();
        let heading = if edit.menu {
            Rect::default()
        } else {
            Modal::drag_heading(card)
        };
        Some((card, heading))
    }
}

impl Geometry {
    pub fn new(layout: Layout, edit: &CompressEdit) -> Self {
        let height = if edit.passwords.is_some() {
            ENCRYPTED
        } else {
            CONTENT
        };
        let modal = Modal::new(layout.dialog, 480, 1, height);
        let c = modal.content();
        let name = Rect::new(c.x, c.y + NAME_TOP, c.width - SUFFIX - 8, FIELD);
        let half = (c.width - 12) / 2;
        let password = Rect::new(c.x, c.y + PASSWORD_TOP, half, FIELD);
        Self {
            modal,
            name,
            suffix: Rect::new(c.right() - SUFFIX, name.y, SUFFIX, FIELD),
            note: Rect::new(c.x, name.bottom() + 4, c.width, 16),
            encrypt: Rect::new(c.x, c.y + CHECK_TOP, 208, 28),
            password,
            confirm: Rect::from_edges(
                password.right() + 12,
                password.y,
                c.right(),
                password.bottom(),
            ),
            actions: modal.buttons(),
            window: layout.full,
        }
    }

    /// Keep the action row visible. The shared dropdown fits above its anchor.
    pub fn menu(&self) -> Dropdown {
        let limit = Rect::from_edges(
            self.window.x,
            self.window.y,
            self.window.right(),
            self.actions[0].y - 8,
        );
        self.trigger().in_menu(limit)
    }

    pub fn trigger(&self) -> Dropdown {
        Dropdown::new(self.suffix, ArchiveFormat::ALL.len())
    }

    /// The open list's rectangle.
    pub fn menu_area(&self) -> Rect {
        self.menu()
            .menu_area()
            .expect("in_menu dropdown has a list")
    }

    pub fn format_hit(&self, x: i32, y: i32) -> Option<usize> {
        self.menu()
            .options(0)
            .find(|(_, area)| area.contains(x, y))
            .map(|(index, _)| index)
    }
}
