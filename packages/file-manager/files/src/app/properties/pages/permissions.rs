use stilra_app::ui::{
    Rect,
    widgets::{Brush, Checkbox, Dropdown},
};

use super::{BODY, CAPTION, Page, Target};
use crate::app::properties::{State, eases::Slot, picker};

impl State {
    pub(super) fn permissions(&self, brush: &mut Brush, page: Page) {
        let Some(data) = self.data.as_ref() else {
            return;
        };

        let ownership = page.group(0, 2);
        ownership.paint(brush, "Ownership");

        for group in [false, true] {
            let (label, kind) = if group {
                ("Group", picker::Kind::Group)
            } else {
                ("Owner", picker::Kind::Owner)
            };
            let area = page.owner(group);
            let text = kind.identity(data);
            ownership.label(brush, usize::from(group), label);
            Dropdown::new(area, kind.len(data))
                .selected_amount(self.ease(Slot::Open(group)))
                .disabled_amount(self.ease(Slot::Busy))
                .paint_feedback(
                    brush,
                    &text,
                    Default::default(),
                    Some(self.tint(Target::Owner(group))),
                );
        }

        let access = page.group(128, 4);
        access.paint(brush, "Access");
        access.label(brush, 0, "Who");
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
                    y: access.row(0).y,
                    height: access.row(0).height,
                    ..cell
                },
                brush.theme.text2,
            );
        }

        for (class, label) in ["Owner", "Group", "Others"].into_iter().enumerate() {
            access.label(brush, class + 1, label);

            for right in 0..3 {
                let mask = permission_bit(class, right);

                if !symlinks {
                    let target = Target::Permission(class, right);
                    self.eased(
                        checkbox(page.permission(class, right), self.bit(mask)),
                        target,
                    )
                    .paint(brush, Default::default());
                }
            }
        }

        self.permission_scope(brush, page, symlinks);

        if let Some(picker) = &self.account_picker {
            picker.paint(brush, data, page, self);
        }
    }

    fn permission_scope(&self, brush: &mut Brush, page: Page, symlinks: bool) {
        let Some(data) = self.data.as_ref() else {
            return;
        };

        if symlinks {
            brush.label_left(
                "Symbolic link access follows its target",
                BODY,
                page.row(336, 48),
                brush.theme.text2,
            );
        } else if data.entries.iter().any(|entry| entry.directory) {
            let control = Checkbox::new(page.row(336, 34), self.recursive);
            self.eased(control, Target::Scope)
                .label("Apply to enclosed items")
                .paint(brush, Default::default());
            let inset = Rect {
                x: page.0.x + 29,
                width: page.0.width - 29,
                ..page.row(370, 19)
            };

            brush.label_left(
                "Include files and subfolders",
                CAPTION,
                inset,
                brush.theme.text2,
            );
        } else if data.entries.iter().all(|entry| entry.regular) {
            self.eased(checkbox(page.row(336, 48), self.bit(0o100)), Target::Scope)
                .label("Allow executing as program")
                .paint(brush, Default::default());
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
