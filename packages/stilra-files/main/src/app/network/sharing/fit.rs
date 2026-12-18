//! Sizes that depend on the content: dropdown triggers that fit their value,
//! and the details that grow in once something is shared.
use super::{Line, Sharing, paint::CHOICE, paint::LABEL};
use files_ops::devices::sharing::Access;
use stilra_app::ui::{Text, text::Style};

/// Space the trigger adds around its text: padding and the chevron.
const TRIGGER_PAD: i32 = 36;
/// Icon and gaps before a row's own label.
const LABEL_PAD: i32 = 40;
/// How long Addresses take to appear, in nanoseconds.
pub(super) const REVEAL_NS: u64 = 220_000_000;

impl Sharing {
    /// The first line still appearing and how far it is, until fully shown.
    pub(super) fn reveal_from(&self, lines: &[Line]) -> Option<(usize, f32)> {
        if self.reveal >= 1. {
            return None;
        }
        let from = lines
            .iter()
            .position(|line| matches!(line, Line::Disclosure(_)))?;
        Some((from, self.reveal))
    }

    /// A line that has not finished appearing: no pointer, key or copy.
    pub(super) fn hidden(&self, index: usize) -> bool {
        self.reveal_from(&self.lines())
            .is_some_and(|(from, _)| index >= from)
    }

    /// The value a row's dropdown shows, and the label beside it.
    fn trigger(line: &Line) -> Option<(&str, String)> {
        Some(match line {
            Line::Available(value) => (value.as_str(), "Available on".into()),
            Line::Here(name, private, _) => {
                (if *private { "Private" } else { "Public" }, name.clone())
            }
            Line::Person {
                name, note, access, ..
            } => (
                if *access == Access::ReadWrite {
                    "Can edit"
                } else {
                    "Can view"
                },
                format!("{name} {note}"),
            ),
            Line::Device { name, waiting, .. } => {
                (if *waiting { "Waiting" } else { "Allowed" }, name.clone())
            }
            Line::Banned(_, name, _) => ("Blocked", name.clone()),
            _ => return None,
        })
    }

    /// A row's trigger width: its value and chevron, never under `CHOICE`,
    /// and leaving the row's own label its room.
    pub(super) fn choice_width(&self, text: &mut Text, line: &Line, row: i32) -> i32 {
        let Some((value, label)) = Self::trigger(line) else {
            return CHOICE;
        };
        let need = text.measure(value, Style::new(13, 400)) + TRIGGER_PAD;
        let room = row - LABEL_PAD - text.measure(&label, LABEL);
        need.min(room).max(CHOICE)
    }
}

impl Sharing {
    pub(in crate::app::network) fn advance(&mut self, now: u64, animate: bool) -> bool {
        self.sample = if animate { now } else { u64::MAX };
        let menu = self.popup.as_mut().is_some_and(|popup| {
            popup.menu.set_frame(now, animate);
            popup.menu.scroll_tick().1
        });
        let revealing = self.advance_reveal(now, animate);
        menu || revealing || animate && self.pointer.moving(now, |_| true)
    }

    /// Fade and grow the addresses in after sharing turns on; true while moving.
    fn advance_reveal(&mut self, now: u64, animate: bool) -> bool {
        if !self.shared() {
            self.reveal = 0.;
            self.reveal_from_ns = None;
            return false;
        }
        if self.reveal >= 1. {
            return false;
        }
        if !animate {
            self.reveal = 1.;
            return false;
        }
        let from = *self.reveal_from_ns.get_or_insert(now);
        let linear = (now.saturating_sub(from) as f32 / REVEAL_NS as f32).min(1.);
        self.reveal = stilra_app::ui::interact::Ease::smoothstep(linear);
        self.reveal < 1.
    }
}
