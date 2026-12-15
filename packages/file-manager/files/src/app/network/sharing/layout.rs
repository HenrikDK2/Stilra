use super::*;
use stilra_app::ui::{
    Rect, Text,
    widgets::{ConfirmDialog, Dropdown, Modal, PropertyRow, segments},
};

pub(super) fn right(r: Rect, width: i32) -> Rect {
    Rect::new(r.right() - width, r.y, width, r.height)
}

pub(super) struct Layout {
    pub modal: Modal,
    pub buttons: [Rect; 2],
    pub offset: i32,
}

impl Sharing {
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
        let r = self.modal.title();
        Rect::new(r.x, r.y + y, r.width, height)
    }
    pub fn column(&self, y: i32, width: i32) -> Rect {
        let r = self.row(y, 36);
        right(r, r.width - width)
    }
    pub fn list(&self) -> Rect {
        self.row(178 + self.offset, 88)
    }
    pub fn person(&self, d: &Sharing, i: usize) -> Rect {
        if d.page == Page::Managed {
            self.row(184 + self.offset + d.scroll.row_top(i), 32)
        } else {
            self.row(148, 32)
        }
    }
    pub fn permissions(&self, d: &Sharing, i: usize) -> Dropdown {
        Dropdown::new(right(self.person(d, i), 152), if i == 0 { 2 } else { 3 })
            .in_menu(self.modal.bounds().inset(40))
    }
    pub fn segment_row(&self, d: &Sharing) -> Rect {
        self.column(
            if d.page == Page::Legacy {
                if d.renamed() { 164 } else { 148 }
            } else {
                112
            },
            124,
        )
    }
    pub fn property<'a>(
        &self,
        page: Page,
        c: Control,
        value: &'a str,
        renamed: bool,
    ) -> PropertyRow<'a> {
        let (y, label) = match c {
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
        let mut r = self.row(y, 32);
        r.x -= 6;
        r.width += 6;
        PropertyRow::new(r, label, value, 0)
            .path()
            .value_style(Modal::BODY)
    }
    pub fn rect(&self, d: &Sharing, c: Control) -> Rect {
        match c {
            Name => self.column(60, 108),
            Password => right(self.row(6, 32), 176),
            Add => right(self.row(144 + self.offset, 32), 112),
            Person => right(self.person(d, d.person), 152),
            Account => self.column(60, 124),
            Read | Write => segments(self.segment_row(d), 2)[usize::from(c == Write)],
            Extra => Rect::new(self.modal.title().x, self.buttons[0].y, 126, 32),
            Secondary => self.buttons[0],
            Primary => self.buttons[1],
            _ => Rect::default(),
        }
    }
    fn popup(&self, d: &Sharing, x: i32, y: i32) -> Option<usize> {
        if d.page == Page::AddPerson {
            let bounds = d.dropdown.bounds(self.rect(d, Account), d.accounts.len());
            d.dropdown.hit(bounds, x, y)
        } else {
            self.permissions(d, d.person)
                .options(0)
                .find(|(_, r)| r.contains(x, y))
                .map(|(i, _)| i)
        }
    }
    pub fn hit(&self, d: &Sharing, text: &mut Text, (x, y): (i32, i32)) -> Option<Target> {
        if d.choice.is_some() {
            return Some(self.popup(d, x, y).map_or(Target::Outside, Target::Option));
        }
        if d.page == Page::Managed
            && d.enabled(Person)
            && self.list().contains(x, y)
            && let Some(i) = d.scroll.row_at(y - self.list().y)
            && self.person(d, i).contains(x, y)
        {
            return Some(Target::Person(i));
        }
        CONTROLS
            .into_iter()
            .find(|&c| {
                if !d.enabled(c) {
                    return false;
                }
                let rect = match c {
                    Address | Remove | Enable => self
                        .property(d.page, c, &d.copy_value(c).unwrap_or_default(), d.renamed())
                        .target(text),
                    Person if d.page == Page::Managed => return false,
                    _ => self.rect(d, c),
                };
                rect.contains(x, y)
            })
            .map(Target::Button)
    }
}
