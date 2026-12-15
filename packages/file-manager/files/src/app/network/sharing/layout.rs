use super::*;
use stilra_app::ui::{
    Rect, Text,
    widgets::{ConfirmDialog, Dropdown, Modal, PropertyRow, segments},
};

pub(super) fn right(rect: Rect, width: i32) -> Rect {
    Rect::new(rect.right() - width, rect.y, width, rect.height)
}

pub(super) struct Layout {
    pub modal: Modal,
    pub buttons: [Rect; 2],
    pub offset: i32,
}

impl Sharing {
    pub(in crate::app::network) fn drag_area(&self, text: &mut Text, bounds: Rect) -> (Rect, Rect) {
        if self.password.is_some() {
            let card = password::modal(bounds).bounds();
            return (card, Modal::drag_heading(card));
        }
        let layout = self.layout(text, bounds);
        let card = layout.modal.bounds();
        if self.choice.is_some() {
            return (card, Rect::default());
        }
        let mut heading = Modal::drag_heading(card);
        if self.page == Page::Managed {
            heading.width = (layout.rect(self, Password).x - heading.x).max(0);
        }
        (card, heading)
    }

    pub(super) fn confirmation(&self) -> Option<(String, &'static str, &'static str)> {
        match self.page {
            Page::Stop => Some((
                format!("Stop sharing {}?", self.share()?.name()),
                "New connections will stop. Existing sessions may stay open. Your files and Samba accounts won’t change.",
                "Stop sharing",
            )),
            Page::Revoke => Some((
                format!("Remove {}’s access?", self.people[self.person].0),
                "After you save, this person won’t be able to reconnect. Their account and other shares won’t change.",
                "Remove",
            )),
            _ => None,
        }
    }
    pub(super) fn renamed(&self) -> bool {
        self.share().is_some_and(|s| s.name() != self.name.value())
    }
    pub(super) fn private(&self) -> bool {
        self.people.len() == 1 && self.status.as_ref().is_some_and(|s| s.blocked_at.is_some())
    }
    pub(super) fn layout(&self, text: &mut Text, bounds: Rect) -> Layout {
        let expanded = self.private() || self.renamed() || self.invalid().is_some();
        let height = match self.page {
            Page::Managed if expanded => 396,
            Page::Managed => 376,
            Page::Legacy => 352,
            Page::AddPerson => 308,
            Page::Transfer | Page::Ready | Page::Setup | Page::Conflict => 388,
            _ => 272,
        };
        let modal = Modal::at(
            if let Some((title, body, _)) = self.confirmation() {
                ConfirmDialog::new().card(text, bounds, &title, body)
            } else {
                Modal::centered(bounds, 548, height)
            },
            1,
        );
        Layout {
            modal,
            buttons: modal.buttons(),
            offset: if self.renamed() && self.invalid().is_none() {
                16
            } else {
                -8
            },
        }
    }
}

impl Layout {
    pub fn row(&self, y: i32, height: i32) -> Rect {
        let rect = self.modal.title();
        Rect::new(rect.x, rect.y + y, rect.width, height)
    }
    pub fn column(&self, y: i32, width: i32) -> Rect {
        let rect = self.row(y, 36);
        right(rect, rect.width - width)
    }
    pub fn list(&self) -> Rect {
        self.row(178 + self.offset, 88)
    }
    pub fn person(&self, dialog: &Sharing, i: usize) -> Rect {
        if dialog.page == Page::Managed {
            self.row(184 + self.offset + dialog.scroll.row_top(i), 32)
        } else {
            self.row(148, 32)
        }
    }
    pub fn permissions(&self, dialog: &Sharing, i: usize) -> Dropdown {
        Dropdown::new(
            right(self.person(dialog, i), 152),
            if i == 0 { 2 } else { 3 },
        )
        .in_menu(self.modal.bounds().inset(40))
    }
    pub fn segment_row(&self, dialog: &Sharing) -> Rect {
        self.column(
            if dialog.page == Page::Legacy {
                if dialog.renamed() { 164 } else { 148 }
            } else {
                112
            },
            124,
        )
    }
    pub fn property<'a>(
        &self,
        page: Page,
        control: Control,
        value: &'a str,
        renamed: bool,
    ) -> PropertyRow<'a> {
        let (y, label) = match control {
            Enable if page == Page::Failure => (64, "Add in NixOS"),
            Enable => (148, "Add"),
            Remove => (if page == Page::Conflict { 208 } else { 188 }, "Remove"),
            _ if matches!(page, Page::Managed | Page::Legacy) => (
                100,
                if renamed {
                    "Current address"
                } else {
                    "SMB address"
                },
            ),
            _ if matches!(page, Page::Restricted | Page::NameConflict) => (64, "SMB address"),
            _ => (56, "SMB address"),
        };
        let mut rect = self.row(y, 32);
        rect.x -= 6;
        rect.width += 6;
        PropertyRow::new(rect, label, value, 0)
            .path()
            .value_style(Modal::BODY)
    }
    pub fn rect(&self, dialog: &Sharing, control: Control) -> Rect {
        match control {
            Name => self.column(60, 108),
            Password => right(self.row(6, 32), 176),
            Add => right(self.row(144 + self.offset, 32), 112),
            Person => right(self.person(dialog, dialog.person), 152),
            Account => self.column(60, 124),
            Read | Write => segments(self.segment_row(dialog), 2)[usize::from(control == Write)],
            Extra => Rect::new(self.modal.title().x, self.buttons[0].y, 126, 32),
            Secondary => self.buttons[0],
            Primary => self.buttons[1],
            _ => Rect::default(),
        }
    }
    fn popup(&self, dialog: &Sharing, x: i32, y: i32) -> Option<usize> {
        if dialog.page == Page::AddPerson {
            let bounds = dialog
                .dropdown
                .bounds(self.rect(dialog, Account), dialog.accounts.len());
            dialog.dropdown.hit(bounds, x, y)
        } else {
            self.permissions(dialog, dialog.person)
                .options(0)
                .find(|(_, rect)| rect.contains(x, y))
                .map(|(i, _)| i)
        }
    }
    pub fn hit(&self, dialog: &Sharing, text: &mut Text, (x, y): (i32, i32)) -> Option<Target> {
        if dialog.choice.is_some() {
            return Some(
                self.popup(dialog, x, y)
                    .map_or(Target::Outside, Target::Option),
            );
        }
        if dialog.page == Page::Managed
            && dialog.enabled(Person)
            && self.list().contains(x, y)
            && let Some(i) = dialog.scroll.row_at(y - self.list().y)
            && self.person(dialog, i).contains(x, y)
        {
            return Some(Target::Person(i));
        }
        CONTROLS
            .into_iter()
            .find(|&control| {
                if !dialog.enabled(control) {
                    return false;
                }
                let rect = match control {
                    Address | Remove | Enable => self
                        .property(
                            dialog.page,
                            control,
                            &dialog.copy_value(control).unwrap_or_default(),
                            dialog.renamed(),
                        )
                        .target(text),
                    Person if dialog.page == Page::Managed => return false,
                    _ => self.rect(dialog, control),
                };
                rect.contains(x, y)
            })
            .map(Target::Button)
    }
}
