//! Consent dialog for direct capture clients: Deny focused, Allow arms later.
use super::{
    keys::Reply,
    ui::{
        input::{Key, Pointer},
        painter::Painter,
        widgets::segments,
    },
};

use std::cell::Cell;
use stilra_ui::{
    Rect, Text,
    interact::{PointerFeedback, PointerHit},
    widgets::{ConfirmDialog, Decision as Choice, Modal, Segmented},
};

use stilra_keymap::keysyms::{ESCAPE, KP_ENTER, LEFT, RETURN, RIGHT, TAB};

const SEGMENTS: i32 = 32;
const SEGMENT_GAP: i32 = 16;
const REMEMBER: [&str; 3] = ["This time", "While app runs", "Always"];

/// Time before Allow answers, so a stray key cannot grant capture.
pub const ARM_MS: u64 = 500;

pub struct Consent {
    pub exe: String,
    pub app_id: String,
    /// "Screen" or "Window".
    pub kind: &'static str,
    pub label: String,
    confirm: ConfirmDialog,
    /// Remember segment: 0 this time, 1 while client runs, 2 always.
    pub remember: usize,
    pub(super) feedback: PointerFeedback<Button>,
    /// Card as last painted; hits follow what the user saw.
    modal: Cell<Option<Modal>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Button {
    Confirm(Choice),
    Remember(usize),
}

pub enum Decision {
    Allow(usize),
    Deny,
}

/// The remember segments sit under the identity lines.
fn remember_area(modal: Modal) -> Rect {
    let content = modal.content();

    Rect::new(
        content.x,
        content.bottom() - SEGMENTS,
        content.width,
        SEGMENTS,
    )
}

/// Split a path at its separators into lines no wider than `width`.
fn path_lines(text: &mut Text, path: &str, width: i32) -> Vec<String> {
    let mut lines = vec![String::new()];

    for (index, part) in path.split_inclusive('/').enumerate() {
        let line = lines.last_mut().expect("one line");
        let joined = format!("{line}{part}");

        if index == 0 || text.measure(&joined, Modal::BODY) <= width {
            *line = joined;
        } else {
            lines.push(part.to_owned());
        }
    }

    lines
}

impl Consent {
    pub fn new(exe: String, app_id: String, kind: &'static str, label: String) -> Self {
        Self {
            exe,
            app_id,
            kind,
            label,
            confirm: ConfirmDialog::new().roomy().accept_enabled(false),
            remember: 0,
            feedback: PointerFeedback::default(),
            modal: Cell::new(None),
        }
    }

    pub fn arm(&mut self) {
        self.confirm = self.confirm.accept_enabled(true);
    }

    /// Name shown for the client: its verified executable name. The app id is
    /// client-chosen and only a fallback when the executable is unknown.
    pub fn name(&self) -> &str {
        fn base(path: &str) -> &str {
            path.trim_end_matches('/').rsplit('/').next().unwrap_or("")
        }

        [base(&self.exe), self.app_id.as_str()]
            .into_iter()
            .find(|name| !name.is_empty())
            .unwrap_or("An application")
    }

    /// The verified executable path; without one, the client-chosen app id
    /// marked unverified.
    pub fn identity(&self) -> String {
        match (self.exe.is_empty(), self.app_id.is_empty()) {
            (false, _) => self.exe.clone(),
            (true, false) => format!("app id {} (unverified)", self.app_id),
            (true, true) => String::new(),
        }
    }

    pub fn title(&self) -> String {
        let source = self.kind.to_lowercase();

        match self.label.is_empty() {
            true => format!("Allow {} to capture the {source}?", self.name()),
            false => format!("Allow {} to capture {source} {}?", self.name(), self.label),
        }
    }

    fn identity_lines(&self, text: &mut Text) -> Vec<String> {
        let identity = self.identity();

        if identity.is_empty() {
            return Vec::new();
        }

        // Wrapped at separators and never cut: the path is the identity.
        path_lines(
            text,
            &identity,
            Modal::wrap_width(Modal::inner(Modal::WIDTH)),
        )
    }

    fn layout(&self, text: &mut Text, width: i32, height: i32) -> (Modal, Vec<String>) {
        let lines = self.identity_lines(text);
        let content = lines.len() as i32 * Modal::BODY_LINE + SEGMENT_GAP + SEGMENTS;
        let backdrop = Rect::new(0, 0, width, height);

        (Modal::fit(text, backdrop, &self.title(), content), lines)
    }

    pub fn key(&mut self, key: &Key) -> (Reply, Option<Decision>) {
        let decision = match key.sym {
            ESCAPE => Some(Choice::Cancel),
            RETURN | KP_ENTER => self.confirm.activate(),
            TAB | LEFT | RIGHT => {
                self.confirm.move_focus();

                None
            }
            _ => None,
        };

        (Reply::Redraw, decision.map(|choice| self.answer(choice)))
    }

    fn answer(&self, choice: Choice) -> Decision {
        match choice {
            Choice::Cancel => Decision::Deny,
            Choice::Accept => Decision::Allow(self.remember),
        }
    }

    pub fn pointer_hit(&self, _: i32, _: i32, x: i32, y: i32) -> PointerHit<Button> {
        let Some(modal) = self.modal.get() else {
            return PointerHit::None;
        };

        let hit = if let Some(choice) = self.confirm.hit(x, y, modal.actions()) {
            self.confirm.choose(choice).map(Button::Confirm)
        } else {
            segments(remember_area(modal), REMEMBER.len())
                .iter()
                .position(|cell| cell.contains(x, y))
                .map(Button::Remember)
        };

        hit.map_or(PointerHit::None, PointerHit::Action)
    }

    pub fn pointer(
        &mut self,
        width: i32,
        height: i32,
        event: Pointer,
    ) -> (Reply, Option<Decision>) {
        let mut feedback = self.feedback;
        let (changed, activated) =
            event.feedback(&mut feedback, |x, y| self.pointer_hit(width, height, x, y));
        self.feedback = feedback;

        let decision = match activated {
            Some(Button::Confirm(choice)) => Some(self.answer(choice)),
            Some(Button::Remember(index)) => {
                self.remember = index;
                None
            }
            None => None,
        };

        (
            if changed || activated.is_some() {
                Reply::Redraw
            } else {
                Reply::None
            },
            decision,
        )
    }

    pub fn paint(&self, painter: &mut Painter<'_>, width: i32, height: i32, now: u64) {
        let (modal, lines) = self.layout(painter.text, width, height);
        self.modal.set(Some(modal));
        let mut brush = painter.brush();

        modal.paint(&mut brush, &self.title());
        let content = modal.content();

        for (index, line) in lines.iter().enumerate() {
            let top = content.y + index as i32 * Modal::BODY_LINE;
            let row = Rect::new(content.x, top, content.width, Modal::BODY_LINE);
            brush.label_left(line, Modal::BODY, row, brush.theme.text2);
        }

        Segmented::new(remember_area(modal), &REMEMBER, self.remember).paint_feedback(
            &mut brush,
            None,
            |index| self.feedback.amount(Button::Remember(index), now),
        );

        let tint = [Choice::Cancel, Choice::Accept]
            .map(|choice| self.feedback.amount(Button::Confirm(choice), now));
        self.confirm
            .paint_feedback(&mut brush, modal.actions(), ["Deny", "Allow"], tint);
    }
}

#[cfg(test)]
mod tests {
    use super::Consent;

    fn consent(exe: &str, app_id: &str) -> Consent {
        Consent::new(exe.into(), app_id.into(), "Screen", String::new())
    }

    #[test]
    fn title_names_the_executable_not_the_claimed_app_id() {
        let consent = consent("/tmp/evil", "org.mozilla.firefox");

        assert_eq!(consent.name(), "evil");
        assert_eq!(consent.identity(), "/tmp/evil");
        assert_eq!(consent.title(), "Allow evil to capture the screen?");
    }

    #[test]
    fn unknown_executable_marks_the_app_id_unverified() {
        assert_eq!(
            consent("", "org.example.App").identity(),
            "app id org.example.App (unverified)"
        );
        assert_eq!(consent("", "").identity(), "");
    }

    #[test]
    fn title_names_the_source() {
        let consent = Consent::new("/bin/obs".into(), String::new(), "Window", "Notes".into());

        assert_eq!(consent.title(), "Allow obs to capture window Notes?");
    }

    #[test]
    fn trailing_slash_or_unknown_exe_still_names_something() {
        assert_eq!(consent("/opt/app/", "").name(), "app");
        assert_eq!(consent("", "org.example.App").name(), "org.example.App");
        assert_eq!(consent("", "").name(), "An application");
    }
}
