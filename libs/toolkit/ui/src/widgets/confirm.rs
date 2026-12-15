use crate::{IconKind, Rect, Text};

use super::{Brush, DialogActions, DialogHeading, Modal, dialog_controls::trailing_actions};

const MAX_LINES: usize = 3;

/// Outcome of activating one of a confirmation dialog's two controls.
///
/// ```text
/// use stilra_ui::widgets::{ConfirmDialog, Decision};
///
/// let mut dialog = ConfirmDialog::new();
/// assert_eq!(dialog.activate(), Some(Decision::Cancel));
/// dialog.move_focus();
/// assert_eq!(dialog.activate(), Some(Decision::Accept));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Decision {
    #[default]
    Cancel,
    Accept,
}

/// Two-button confirmation controls. The app supplies the footer rectangle,
/// paints the surrounding content, and translates input into focus and actions.
///
/// ```text
/// use stilra_ui::{Rect, widgets::{ConfirmDialog, Decision}};
///
/// let dialog = ConfirmDialog::new().gap(8).accept_enabled(false);
/// let footer = Rect::new(0, 0, 208, 36);
/// assert_eq!(dialog.hit(150, 18, footer), Some(Decision::Accept));
/// assert_eq!(dialog.activate(), Some(Decision::Cancel));
/// assert_eq!(dialog.choose(Decision::Accept), None);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct ConfirmDialog {
    icon: Option<IconKind>,
    widths: [i32; 2],
    focus: Decision,
    gap: i32,
    accept_enabled: bool,
    destructive: bool,
    rings: Option<[f32; 2]>,
}

impl Default for ConfirmDialog {
    fn default() -> Self {
        Self {
            icon: None,
            widths: Modal::BUTTONS,
            focus: Decision::Cancel,
            gap: 8,
            accept_enabled: true,
            destructive: false,
            rings: None,
        }
    }
}

impl ConfirmDialog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Use a dialog heading and its wrapped message in place of a plain title.
    pub fn icon(mut self, icon: IconKind) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Keep a long primary action and its pointer target at the same width.
    pub fn primary_label(mut self, label: &str) -> Self {
        self.widths[1] = Modal::button_width(label, true);
        self
    }

    pub fn gap(mut self, gap: i32) -> Self {
        self.gap = gap.max(0);
        self
    }

    pub fn accept_enabled(mut self, enabled: bool) -> Self {
        self.accept_enabled = enabled;
        self
    }

    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Eased focus ring visibility of Cancel and the accept button, replacing the snapping ring.
    pub fn focus_rings(mut self, rings: [f32; 2]) -> Self {
        self.rings = Some(rings);
        self
    }

    pub fn focus(self) -> Decision {
        self.focus
    }

    /// Focus a control and return whether the focus changed.
    pub fn focus_on(&mut self, next: Decision) -> bool {
        let changed = self.focus != next;
        self.focus = next;

        changed
    }

    /// Handle a pressed Linux key code. Return a decision on activation or Escape.
    pub fn key(&mut self, code: u32) -> Option<Decision> {
        const ESCAPE: u32 = 1;
        const TAB: u32 = 15;
        const ENTER: u32 = 28;
        const SPACE: u32 = 57;
        const LEFT: u32 = 105;
        const RIGHT: u32 = 106;

        match code {
            ESCAPE => Some(Decision::Cancel),
            ENTER | SPACE => self.activate(),
            TAB | LEFT | RIGHT => {
                self.move_focus();
                None
            }
            _ => None,
        }
    }

    pub fn move_focus(&mut self) {
        self.focus = match self.focus {
            Decision::Cancel => Decision::Accept,
            Decision::Accept => Decision::Cancel,
        };
    }

    fn button(self, decision: Decision, footer: Rect) -> Rect {
        let index = match decision {
            Decision::Cancel => 0,
            Decision::Accept => 1,
        };

        trailing_actions(footer, self.gap, self.widths)[index]
    }

    /// The button row of a confirmation `card`.
    pub fn footer(self, card: Rect) -> Rect {
        Modal::at(card, 1).actions()
    }

    /// Size a confirmation card for its heading, wrapped message and actions.
    pub fn card(self, text: &mut Text, backdrop: Rect, title: &str, body: &str) -> Rect {
        if let Some(icon) = self.icon {
            let width = 480.min(backdrop.width - 24);
            let heading = DialogHeading::new(icon, title, body).measured(
                text,
                Modal::inner(width),
                MAX_LINES,
            );
            return Modal::headed(backdrop, width, heading.height(), 0).bounds();
        }

        let width = Modal::inner(Modal::WIDTH.min(backdrop.width - 24)).min(296);
        let lines = text
            .wrap(body, Modal::BODY, Modal::wrap_width(width), MAX_LINES)
            .len()
            .max(1);

        Modal::new(backdrop, Modal::WIDTH, 1, lines as i32 * Modal::BODY_LINE).bounds()
    }

    /// Paint the heading, wrapped message and buttons on a glass card.
    pub fn paint_card(self, brush: &mut Brush, card: Rect, title: &str, body: &str, accept: &str) {
        self.paint_card_feedback(brush, card, (title, body), accept, [0.0; 2]);
    }

    pub fn paint_card_feedback(
        self,
        brush: &mut Brush,
        card: Rect,
        (title, body): (&str, &str),
        accept: &str,
        tint: [f32; 2],
    ) {
        let footer = self.footer(card);

        let modal = Modal::at(card, 1);
        if let Some(icon) = self.icon {
            let heading = DialogHeading::new(icon, title, body).measured(
                brush.text,
                Modal::inner(card.width),
                MAX_LINES,
            );
            modal
                .with_heading(heading.height())
                .paint_heading(brush, &heading);
        } else {
            modal.paint(brush, title);
            let content = modal.content();
            let body_area = Rect::new(content.x, content.y, content.width.min(296), 0);
            Modal::paint_body(brush, body, body_area, MAX_LINES);
        }

        self.paint_feedback(brush, footer, ["Cancel", accept], tint);
    }

    pub fn hit(self, x: i32, y: i32, footer: Rect) -> Option<Decision> {
        [Decision::Cancel, Decision::Accept]
            .into_iter()
            .find(|&choice| self.button(choice, footer).contains(x, y))
    }

    pub fn activate(self) -> Option<Decision> {
        self.choose(self.focus)
    }

    pub fn choose(self, choice: Decision) -> Option<Decision> {
        (choice == Decision::Cancel || self.accept_enabled).then_some(choice)
    }

    pub fn paint(
        self,
        brush: &mut Brush,
        footer: Rect,
        labels: [&str; 2],
        hover: Option<Decision>,
    ) {
        self.paint_buttons(brush, footer, labels, hover, None);
    }

    pub fn paint_feedback(
        self,
        brush: &mut Brush,
        footer: Rect,
        labels: [&str; 2],
        tint: [f32; 2],
    ) {
        self.paint_buttons(brush, footer, labels, None, Some(tint));
    }

    fn paint_buttons(
        self,
        brush: &mut Brush,
        footer: Rect,
        labels: [&str; 2],
        hover: Option<Decision>,
        tint: Option<[f32; 2]>,
    ) {
        let focus = usize::from(self.focus == Decision::Accept);
        let hover = hover.map(|choice| usize::from(choice == Decision::Accept));
        let buttons =
            [Decision::Cancel, Decision::Accept].map(|choice| self.button(choice, footer));
        let actions = DialogActions::new(labels[1])
            .cancel(labels[0])
            .enabled(self.accept_enabled)
            .destructive(self.destructive)
            .focus(Some(focus))
            .hover(hover)
            .focus_rings(self.rings)
            .pointer_tint(tint.unwrap_or([0.0; 2]));

        actions.paint_in(brush, buttons);
    }
}

#[test]
fn confirmation_preserves_the_body_gap_when_the_filename_wraps() {
    use crate::{Scale, Shapes, Theme, Widgets};

    let mut text = Text::new("Inter", "monospace");
    let title = "Replace existing file?";
    let body = "client report final revised before publication.pdf";
    let dialog = ConfirmDialog::new().destructive();
    for width in [300, 640] {
        let area = Rect::new(0, 0, width, 260);
        let card = dialog.card(&mut text, area, title, body);
        let modal = Modal::at(card, 1);
        let content = modal.content();
        let body_width = Modal::wrap_width(content.width.min(296));
        let lines = text.wrap(body, Modal::BODY, body_width, MAX_LINES).len();
        assert_eq!(content.height, lines as i32 * Modal::BODY_LINE);
        for units in [120, 138, 240] {
            let scale = Scale::from_units(units);
            let bounds = area.scaled(scale);
            let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
            Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
                &mut pixels,
                area,
                scale,
                |brush| {
                    dialog.paint_card(brush, card, title, body, "Replace");
                },
            );

            let footer = dialog.footer(card);
            let gap = footer.scaled(scale).y - content.scaled(scale).bottom();
            assert!((gap - scale.physical(20)).abs() <= 1);
            let stride = bounds.width as usize;
            let uniform = |y: i32| {
                let row = &pixels[y as usize * stride..][..stride];
                let content = content.scaled(scale);
                row[content.x as usize..content.right() as usize]
                    .iter()
                    .all(|pixel| *pixel == row[content.x as usize])
            };
            let ink = content.scaled(scale);
            assert!((ink.y..ink.bottom()).any(|y| !uniform(y)));
            assert!((ink.bottom()..footer.scaled(scale).y - 1).all(uniform));
        }
    }
}
