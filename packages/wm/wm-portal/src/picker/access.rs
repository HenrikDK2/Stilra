//! Confirmation for the portal frontend's purpose-specific permission prompts.
use super::{
    host::Host,
    surface::{Kind, Surface},
    ui::{
        input::{Key, Pointer},
        painter::Painter,
    },
};

use stilra_keymap::keysyms::{ESCAPE, KP_ENTER, LEFT, RETURN, RIGHT, SPACE, TAB};
use stilra_ui::{
    Rect,
    text::Style,
    widgets::{ConfirmDialog, Decision, DialogCard},
};

pub struct AccessRequest {
    pub handle: String,
    pub title: String,
    pub subtitle: String,
    pub body: String,
    pub deny: String,
    pub grant: String,
}

pub enum AccessOutcome {
    Granted,
    Denied,
    Unavailable,
}

pub(super) struct AccessDialog {
    pub request: AccessRequest,
    pub surface: Surface,
    pub confirm: ConfirmDialog,
    pub hover: Option<Decision>,
}

impl AccessDialog {
    fn card(width: i32, height: i32) -> DialogCard {
        DialogCard::centered(Rect::new(0, 0, width, height), 530, 228.min(height))
    }

    fn footer(card: DialogCard) -> Rect {
        card.footer()
            .place(232.min(card.footer().width), 34, 1.0, 0.0)
    }

    pub fn key(&mut self, key: Key) -> (bool, Option<Decision>) {
        match key.sym {
            ESCAPE => (false, Some(Decision::Cancel)),
            RETURN | KP_ENTER | SPACE => (false, self.confirm.activate()),
            TAB | LEFT | RIGHT => {
                self.confirm.move_focus();
                (true, None)
            }
            _ => (false, None),
        }
    }

    pub fn pointer(&mut self, event: Pointer) -> (bool, Option<Decision>) {
        let size = self.surface.size();
        let footer = Self::footer(Self::card(size.width as i32, size.height as i32));

        match event {
            Pointer::Move(x, y) => {
                let hover = self.confirm.hit(x, y, footer);
                let redraw = self.hover != hover;
                self.hover = hover;
                (redraw, None)
            }
            Pointer::Down(x, y) => (
                false,
                self.confirm
                    .hit(x, y, footer)
                    .and_then(|choice| self.confirm.choose(choice)),
            ),
            Pointer::Leave => (self.hover.take().is_some(), None),
            _ => (false, None),
        }
    }

    pub fn paint(
        request: &AccessRequest,
        confirm: &ConfirmDialog,
        hover: Option<Decision>,
        painter: &mut Painter<'_>,
        width: i32,
        height: i32,
    ) {
        let card = Self::card(width, height);

        card.paint_bordered(&mut painter.brush());
        painter.paragraph(
            &request.title,
            Style::new(17, 650),
            card.row(16, 48),
            2,
            painter.theme.text1,
        );
        painter.paragraph(
            &request.subtitle,
            Style::new(14, 500),
            card.row(68, 38),
            2,
            painter.theme.text1,
        );
        painter.paragraph(
            &request.body,
            Style::new(13, 400),
            card.row(112, 52),
            3,
            painter.theme.text2,
        );
        confirm.paint(
            &mut painter.brush(),
            Self::footer(card),
            [&request.deny, &request.grant],
            hover,
        );
    }
}

impl Host {
    pub fn open_access(&mut self, request: AccessRequest) -> bool {
        if self.link.is_none() {
            return false;
        }

        self.waiting_access.push_back(request);
        self.subscribe();
        self.advance();

        true
    }

    pub fn close_access(&mut self, handle: &str) {
        self.waiting_access
            .retain(|request| request.handle != handle);
        self.access_answers
            .retain(|(answered, _)| answered != handle);

        if self
            .access
            .as_ref()
            .is_some_and(|dialog| dialog.request.handle == handle)
        {
            self.access = None;
            self.advance();
        }
    }

    pub(super) fn show_waiting_access(&mut self) {
        let Some(link) = &mut self.link else {
            return;
        };

        if !link.state.ready() || self.access.is_some() {
            return;
        }

        while let Some(request) = self.waiting_access.pop_front() {
            let Some(surface) = link.overlay(Kind::Access, None, None) else {
                self.access_answers
                    .push((request.handle, AccessOutcome::Unavailable));
                continue;
            };

            self.access = Some(AccessDialog {
                request,
                surface,
                confirm: ConfirmDialog::new(),
                hover: None,
            });
            let _ = link.connection.flush();
            break;
        }
    }

    pub(super) fn access_input(
        &mut self,
        input: impl FnOnce(&mut AccessDialog) -> (bool, Option<Decision>),
    ) -> bool {
        let Some(dialog) = &mut self.access else {
            return false;
        };

        let (redraw, decision) = input(dialog);

        match decision {
            Some(Decision::Accept) => self.access_decide(AccessOutcome::Granted),
            Some(Decision::Cancel) => self.access_decide(AccessOutcome::Denied),
            None => {}
        }

        redraw
    }

    pub(super) fn access_decide(&mut self, outcome: AccessOutcome) {
        if let Some(dialog) = self.access.take() {
            self.access_answers.push((dialog.request.handle, outcome));
            self.advance();
        }
    }
}
