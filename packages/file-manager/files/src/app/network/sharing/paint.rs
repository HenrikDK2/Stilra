use super::*;
use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    text::Style,
    widgets::{
        Avatar, Button, ConfirmDialog, DialogActions, DialogHeading, FormNotice, Modal, TextField,
    },
};

const PERMISSIONS: [&str; 3] = ["Read only", "Read and write", "Remove access…"];
impl Sharing {
    pub(super) fn person_row(&self, brush: &mut Brush, layout: &Layout, i: usize) {
        let row = layout.person(self, i);
        let owner = self.status.as_ref().map_or("", |s| &s.owner);
        let (name, access) = if self.page == Page::Managed {
            let user = &self.people[i];
            (user.0.as_str(), user.1)
        } else {
            (owner, self.access)
        };
        let avatar = Avatar::new(Rect::new(row.x, row.y + 2, 28, 28));
        let label = if name.is_empty() {
            avatar.paint_placeholder(brush);
            "You".into()
        } else {
            avatar.paint_initial(brush, &name.to_uppercase(), Modal::BODY);
            if name == owner {
                format!("{name} (you)")
            } else {
                name.to_owned()
            }
        };
        brush.label_left(
            &label,
            Modal::BODY,
            Rect::new(row.x + 40, row.y, row.width - 204, 32),
            brush.theme.text1,
        );
        let mut state = self.state(Person);
        let target = if self.page == Page::Managed {
            Target::Person(i)
        } else {
            Target::Button(Person)
        };
        state.focus &= i == self.person;
        state.selected = i == self.person && self.choice.is_some();
        let tint = self.pointer.amount(target, self.sample);
        layout.permissions(self, i).paint_feedback(
            brush,
            PERMISSIONS[usize::from(access == Access::ReadWrite)],
            state,
            Some(tint),
        );
    }
    fn popup(&self, brush: &mut Brush, layout: &Layout, index: usize) {
        let tint = |i| self.pointer.amount(Target::Option(i), self.sample);
        if self.page == Page::AddPerson {
            let names: Vec<_> = self
                .accounts
                .iter()
                .map(|name| (name.as_str(), true))
                .collect();
            self.dropdown.paint_feedback(
                brush,
                layout.rect(self, Account),
                &names,
                &self.accounts[self.account],
                |i| if index == i { 1. } else { tint(i) },
            );
        } else {
            layout.permissions(self, self.person).paint_menu_feedback(
                brush,
                self.selected(),
                |i| State {
                    focus: i == index && self.state(Person).focus,
                    ..State::default()
                },
                |i| PERMISSIONS[i],
                |i| Some(tint(i)),
            );
        }
    }

    fn edit_form(&self, brush: &mut Brush, layout: &Layout) {
        brush.label_left(
            "Share name",
            Modal::BODY,
            layout.row(60, 36),
            brush.theme.text1,
        );
        TextField::new(layout.rect(self, Name))
            .rounded(8, 12)
            .error(self.invalid().is_some())
            .paint(
                brush,
                &self.name,
                self.enabled(Name) && self.focus.stop() == Name as usize,
            );
        let draft = self
            .status
            .as_ref()
            .and_then(|s| address(&s.host, self.name.value()));
        if let Some(reason) = self.invalid() {
            FormNotice::Error(reason).paint(brush, layout.row(104, 20));
        } else if self.creating() {
            brush.label_left(
                draft.as_deref().unwrap_or("SMB address unavailable"),
                Modal::BODY,
                layout::right(layout.row(100, 24), layout.modal.title().width - 120),
                brush.theme.text2,
            );
        } else {
            self.property(brush, layout, Address);
            if self.renamed() {
                brush.label_left(
                    "After saving",
                    Modal::BODY,
                    layout.row(132, 22),
                    brush.theme.text1,
                );
                brush.label_right(
                    draft.as_deref().unwrap_or("Unavailable"),
                    Modal::BODY,
                    layout::right(layout.row(132, 22), layout.modal.title().width - 120)
                        .offset(-8, 0),
                    brush.theme.text2,
                );
            }
        }
        if self.page == Page::Legacy {
            let y = if self.renamed() { 164 } else { 148 };
            brush.label_left("Access", Modal::BODY, layout.row(y, 36), brush.theme.text1);
            let detail = if self.segmented() {
                self.segment(brush, layout);
                "All Samba accounts with local access share this setting. Guests can’t connect. Individual controls aren’t available here."
            } else {
                brush.label_right("Custom", Modal::BODY, layout.row(y, 36), brush.theme.text2);
                "Renaming preserves the existing Samba permissions. Guests can’t connect."
            };
            Modal::paint_body(brush, detail, layout.row(y + 52, 60), 3);
        } else {
            self.people_list(brush, layout);
        }
    }

    fn people_list(&self, brush: &mut Brush, layout: &Layout) {
        let head = layout.row(144 + layout.offset, 32);
        brush.label_left(
            "People with access",
            Style::new(14, 500),
            head,
            brush.theme.text1,
        );
        if self.accounts.is_empty() {
            brush.label_right("No guests", Modal::BODY, head, brush.theme.text2);
        } else {
            self.button(brush, layout, Add, "Add person…");
        }
        let clip = brush.painter.clip();
        brush.painter.set_clip(clip.intersection(layout.list()));
        for i in self.scroll.visible() {
            if i > 0 {
                brush.separator(
                    layout
                        .person(self, i)
                        .offset(0, -6)
                        .place(head.width, 1, 0., 0.),
                );
            }
            self.person_row(brush, layout, i);
        }
        brush.painter.set_clip(clip);
        brush.scroll_thumb(
            layout::right(layout.list(), 4).offset(10, 0),
            self.scroll.offset(),
            self.scroll.max(),
        );
        let status = self.status.as_ref().expect("managed");
        if self.private() {
            brush.separator(layout.row(if self.renamed() { 236 } else { 220 }, 1));
            brush.label_left(
                "Only you can open this folder",
                Style::new(14, 500),
                layout.row(if self.renamed() { 240 } else { 232 }, 24),
                brush.theme.text1,
            );
            let reason = if self.creating() {
                format!(
                    "Sign in as {} with your Samba password. To share with others, choose a folder they can open.",
                    status.owner
                )
            } else {
                format!(
                    "{} is private. To share with others, choose a folder they can open.",
                    status.blocked_at.as_ref().unwrap().display()
                )
            };
            Modal::paint_body(
                brush,
                &reason,
                layout.row(if self.renamed() { 264 } else { 260 }, 40),
                2,
            );
        } else {
            let hint = if status.blocked_at.is_some() {
                "Local folder permissions block other accounts."
            } else {
                "No guests. Local permissions still apply."
            };
            brush.label_left(
                hint,
                Modal::BODY,
                layout.row(268 + layout.offset, 20),
                brush.theme.text2,
            );
        }
    }

    pub(in crate::app::network) fn paint(&self, brush: &mut Brush, bounds: Rect) {
        if let Some(prompt) = &self.password {
            return prompt.paint(brush, bounds);
        }
        let layout = self.layout(brush.text, bounds);
        let rings =
            [Secondary, Primary].map(|control| self.focus.amount(control as usize, self.sample));
        let tint = [Secondary, Primary]
            .map(|control| self.pointer.amount(Target::Button(control), self.sample));
        if let Some((title, body, label)) = self.confirmation() {
            ConfirmDialog::new()
                .destructive()
                .focus_rings(rings)
                .accept_enabled(self.enabled(Primary))
                .paint_card_feedback(
                    brush,
                    layout.modal.bounds(),
                    (&title, body),
                    if self.pending.is_some() {
                        "Stopping…"
                    } else {
                        label
                    },
                    tint,
                );
            return;
        }
        layout.modal.paint_card(brush);
        let subtitle = if self.page == Page::AddPerson {
            self.address().unwrap_or_default()
        } else {
            self.path.to_string_lossy().into_owned()
        };
        let mut heading = layout.row(0, 44);
        if self.page == Page::Managed {
            heading.width -= 184;
        }
        DialogHeading::new(IconKind::Ethernet, self.heading(), &subtitle).paint(brush, heading);
        if self.page == Page::Managed {
            self.button(
                brush,
                &layout,
                Password,
                if self.password_notice_until.is_some() {
                    "Password updated"
                } else {
                    "My Samba password…"
                },
            );
        }
        if matches!(self.page, Page::Managed | Page::Legacy) {
            self.edit_form(brush, &layout);
        } else {
            self.paint_extra(brush, &layout);
        }
        if let Some(label) = self.extra_label() {
            self.button(brush, &layout, Extra, label);
        }
        if self.page == Page::Restricted {
            Button::new(layout.buttons[1], "Done")
                .primary()
                .radius(8)
                .paint(brush, self.state(Primary));
        } else {
            let actions = DialogActions::new(self.primary_label())
                .cancel(if self.page == Page::Setup && self.share().is_some() {
                    "Back"
                } else {
                    "Cancel"
                })
                .enabled(self.enabled(Primary))
                .focus_rings(Some(rings))
                .pointer_tint(tint);
            actions.paint_in(brush, layout.buttons);
        }
        if let Some(index) = self.choice {
            self.popup(brush, &layout, index);
        }
    }
}
