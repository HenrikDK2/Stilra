use stilra_app::ui::{Rect, widgets::Modal};

use super::{Dialog, auth, manual};

pub(super) const PITCH: i32 = 44;
const ROW_GAP: i32 = 4;
const ACTION_GAP: i32 = 20;
const HEADER: i32 = 44;
const TRAIL: i32 = 32;

pub(super) struct Geometry {
    pub modal: Modal,
    pub address: Rect,
    pub location: Rect,
    pub refresh: Rect,
    pub manual: Rect,
    pub back: Rect,
    pub list: Rect,
    pub rows: usize,
    pub actions: [Rect; 2],
}

impl Geometry {
    pub fn for_dialog(area: Rect, dialog: &Dialog) -> Self {
        let root = dialog.lists_servers();
        let top = if root { HEADER + 12 } else { 36 + TRAIL + 4 };
        let fixed = 2 * Modal::INSET + top + ACTION_GAP + Modal::ACTIONS;
        let available = (area.height - 32).max(1);
        let capacity = ((available - fixed + ROW_GAP) / PITCH).clamp(1, 6);
        let rows = dialog.entries.len().clamp(1, capacity as usize);
        let height = if dialog.authentication.is_some() {
            auth::height(dialog)
        } else if dialog.manual {
            manual::height()
        } else if let Some(error) = &dialog.error {
            let lines = if error.chars().count() > 52 { 2 } else { 1 };
            fixed + lines * Modal::BODY_LINE
        } else if dialog.entries.is_empty() {
            if root {
                fixed - 12
            } else {
                fixed + Modal::BODY_LINE
            }
        } else {
            fixed + rows as i32 * PITCH - ROW_GAP
        };
        let modal = Modal::at(Modal::centered(area, 480, height.min(available)), 1);
        let title = modal.title();
        let row = |offset, height| Rect::new(title.x, title.y + offset, title.width, height);
        let actions = modal.buttons();
        Self {
            modal,
            address: row(48, 56),
            back: Rect::new(title.x - 8, title.y, 32, 32),
            manual: Rect::new(title.x, actions[0].y, 144, 32),
            refresh: Rect::new(title.right() - 88, title.y + 6, 88, 32),
            location: Rect {
                width: (title.width - 96).max(0),
                ..row(36, TRAIL)
            },
            list: row(
                top,
                (actions[0].y - title.y - top - ACTION_GAP + ROW_GAP).max(0),
            ),
            rows,
            actions,
        }
    }

    pub fn row(&self, top: i32) -> Rect {
        Rect::new(
            self.list.x,
            self.list.y + top,
            self.list.width,
            PITCH - ROW_GAP,
        )
    }

    pub fn track(&self) -> Rect {
        Rect::new(
            self.list.right() + 8,
            self.list.y,
            4,
            self.list.height - ROW_GAP,
        )
    }
}
