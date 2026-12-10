//! Confirmation for the portal frontend's purpose-specific permission prompts.
use super::{
    host::Host,
    surface::{Kind, Surface},
    ui::{
        input::{Key, Pointer},
        painter::Painter,
    },
};

use std::cell::Cell;
use stilra_keymap::keysyms::{ESCAPE, KP_ENTER, LEFT, RETURN, RIGHT, SPACE, TAB};
use stilra_ui::{
    Rect, Text,
    interact::{PointerFeedback, PointerHit},
    widgets::{ConfirmDialog, Decision, Modal},
};

const SUBTITLE_LINES: usize = 2;
const BODY_LINES: usize = 3;
const PARAGRAPH_GAP: i32 = 8;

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
    pub feedback: PointerFeedback<Decision>,
    pub motion: stilra_app::pointer::Motion,
    pub frost: stilra_app::FrostRegion,
    /// Card as last painted; hits follow what the user saw.
    pub modal: Cell<Option<Modal>>,
}

impl AccessDialog {
    /// The caller's heading, then its subtitle and body as quiet paragraphs.
    fn modal(request: &AccessRequest, text: &mut Text, width: i32, height: i32) -> Modal {
        let subtitle = Modal::body_lines(text, &request.subtitle, SUBTITLE_LINES);
        let body = Modal::body_lines(text, &request.body, BODY_LINES);

        let gap = if subtitle > 0 && body > 0 {
            PARAGRAPH_GAP
        } else {
            0
        };
        let content = (subtitle + body) * Modal::BODY_LINE + gap;
        let backdrop = Rect::new(0, 0, width, height);

        Modal::fit(text, backdrop, &request.title, content)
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

    pub fn pointer_hit(&self, x: i32, y: i32) -> PointerHit<Decision> {
        let Some(modal) = self.modal.get() else {
            return PointerHit::None;
        };

        self.confirm
            .hit(x, y, modal.actions())
            .and_then(|choice| self.confirm.choose(choice))
            .map_or(PointerHit::None, PointerHit::Action)
    }

    pub fn pointer(&mut self, event: Pointer) -> (bool, Option<Decision>) {
        let mut feedback = self.feedback;
        let reply = event.feedback(&mut feedback, |x, y| self.pointer_hit(x, y));
        self.feedback = feedback;

        reply
    }

    pub fn paint(
        (request, confirm, laid_out): (&AccessRequest, &ConfirmDialog, &Cell<Option<Modal>>),
        tint: [f32; 2],
        painter: &mut Painter<'_>,
        (width, height): (i32, i32),
    ) {
        let modal = Self::modal(request, painter.text, width, height);
        laid_out.set(Some(modal));
        let mut brush = painter.brush();

        modal.paint(&mut brush, &request.title);
        let content = modal.content();
        let used = Modal::paint_body(&mut brush, &request.subtitle, content, SUBTITLE_LINES);
        let gap = if used > 0 { PARAGRAPH_GAP } else { 0 };
        let body = Rect::new(content.x, content.y + used + gap, content.width, 0);
        Modal::paint_body(&mut brush, &request.body, body, BODY_LINES);
        confirm.paint_feedback(
            &mut brush,
            modal.actions(),
            [&request.deny, &request.grant],
            tint,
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
                confirm: ConfirmDialog::new().roomy(),
                feedback: PointerFeedback::default(),
                motion: stilra_app::pointer::Motion::new(),
                frost: stilra_app::FrostRegion::default(),
                modal: Cell::new(None),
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
