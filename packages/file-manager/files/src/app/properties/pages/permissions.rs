use stilra_app::ui::{
    Rect,
    widgets::{Brush, Checkbox, Dropdown},
};

use super::{BODY, CAPTION, Page, TITLE};
use crate::app::properties::{State, picker};

impl State {
    pub(super) fn permissions(&self, brush: &mut Brush, page: Page) {
        let Some(data) = self.data.as_ref() else {
            return;
        };

        brush.label_left("Ownership", TITLE, page.row(0, 23), brush.theme.text1);

        for group in [false, true] {
            let (label, kind) = if group {
                ("Group", picker::Kind::Group)
            } else {
                ("Owner", picker::Kind::Owner)
            };
            let area = page.owner(group);
            let text = kind.identity(data);
            brush.label_left(
                label,
                CAPTION,
                Rect {
                    y: area.y - 21,
                    height: 18,
                    ..area
                },
                brush.theme.text2,
            );
            Dropdown::new(area, kind.len(data)).paint(
                brush,
                &text,
                stilra_app::ui::interact::State {
                    disabled: self.work.editing,
                    ..Default::default()
                },
            );
        }

        page.line(brush, 105);
        brush.label_left("Access", TITLE, page.row(117, 24), brush.theme.text1);
        brush.label_left("Who", CAPTION, page.row(144, 30), brush.theme.text2);
        let directory = data.entries.iter().all(|entry| entry.directory);
        let symlinks = data.entries.iter().all(|entry| entry.link.is_some());

        for (right, label) in [
            "Read",
            "Write",
            if directory { "Traverse" } else { "Execute" },
        ]
        .into_iter()
        .enumerate()
        {
            let cell = page.permission(0, right);
            brush.label(
                label,
                CAPTION,
                Rect {
                    y: cell.y - 32,
                    height: 30,
                    ..cell
                },
                brush.theme.text2,
            );
        }

        for (class, label) in ["Owner", "Group", "Others"].into_iter().enumerate() {
            page.line(brush, 176 + class as i32 * 46);
            brush.label_left(
                label,
                BODY,
                page.row(176 + class as i32 * 46, 46),
                brush.theme.text1,
            );

            for right in 0..3 {
                let mask = permission_bit(class, right);

                if !symlinks {
                    checkbox(page.permission(class, right), self.bit(mask))
                        .paint(brush, Default::default());
                }
            }
        }

        self.permission_scope(brush, page, symlinks);
    }

    fn permission_scope(&self, brush: &mut Brush, page: Page, symlinks: bool) {
        let Some(data) = self.data.as_ref() else {
            return;
        };

        page.line(brush, 314);

        if symlinks {
            brush.label_left(
                "Symbolic link access follows its target",
                BODY,
                page.row(314, 48),
                brush.theme.text2,
            );
        } else if data.entries.iter().any(|entry| entry.directory) {
            Checkbox::new(page.row(320, 38), self.recursive)
                .label("Apply to enclosed items")
                .paint(brush, Default::default());
            let inset = Rect {
                x: page.0.x + 29,
                width: page.0.width - 29,
                ..page.row(357, 19)
            };

            brush.label_left(
                "Include files and subfolders",
                CAPTION,
                inset,
                brush.theme.text2,
            );
        } else if data.entries.iter().all(|entry| entry.regular) {
            checkbox(page.row(314, 48), self.bit(0o100))
                .label("Allow executing as program")
                .paint(brush, Default::default());
            page.line(brush, 362);
        }
    }
}

pub(in super::super) fn permission_bit(class: usize, right: usize) -> u32 {
    1 << (8 - class * 3 - right)
}

fn checkbox(area: Rect, value: Option<bool>) -> Checkbox<'static> {
    let control = Checkbox::new(area, value.unwrap_or(false));

    if value.is_none() {
        control.mixed()
    } else {
        control
    }
}
