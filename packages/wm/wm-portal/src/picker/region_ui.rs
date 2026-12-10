//! Region overlay: the generic region tool plus the sharing toolbar.
use super::{
    keys::Reply,
    ui::{
        input::{Key, Pointer},
        painter::{Painter, State},
        widgets::{Kind, SMALL},
    },
};

use stilra_ui::{
    Rect, RegionSelection, Rgba, Scale,
    interact::{PointerFeedback, PointerHit},
    text::Style,
    widgets::{Badge, CropFrame},
};

use stilra_keymap::keysyms::{DOWN, ESCAPE, KP_ENTER, LEFT, RETURN, RIGHT, UP};

const NOTICE: Style = Style::new(12, 600);

/// Smallest shareable region edge.
pub const MIN_SIZE: i32 = 64;

pub struct RegionUi {
    pub tool: RegionSelection,
    /// Output the overlay covers.
    pub output: String,
    /// Esc returns to the picker (`true`) or ends the request.
    pub back: bool,
    /// Last shared region on this output, offered by Last.
    pub last: Option<Rect>,
    width: i32,
    height: i32,
    pub feedback: PointerFeedback<Button>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Button {
    Last,
    Back,
    Share,
}

impl RegionUi {
    pub fn new(output: String, width: i32, height: i32, back: bool, last: Option<Rect>) -> Self {
        Self {
            tool: RegionSelection::new(Rect::new(0, 0, width, height)),
            output,
            back,
            last,
            width,
            height,
            feedback: PointerFeedback::default(),
        }
    }

    fn toolbar(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height).place(520, 56, 0.5, 0.94)
    }

    fn buttons(&self) -> [(Button, Rect); 3] {
        let bar = self.toolbar();

        [
            (Button::Last, Rect::new(bar.x + 12, bar.y + 8, 80, 40)),
            (
                Button::Back,
                Rect::new(bar.right() - 12 - 150 - 8 - 110, bar.y + 8, 110, 40),
            ),
            (
                Button::Share,
                Rect::new(bar.right() - 12 - 150, bar.y + 8, 150, 40),
            ),
        ]
    }

    pub fn key(&mut self, key: &Key) -> Reply {
        let step = if key.mods.ctrl() { 10 } else { 1 };

        match key.sym {
            ESCAPE => Reply::Cancel,
            RETURN | KP_ENTER if !self.tool.too_small(MIN_SIZE) => Reply::Share,
            LEFT => self.nudge(-step, 0, key.mods.shift()),
            RIGHT => self.nudge(step, 0, key.mods.shift()),
            UP => self.nudge(0, -step, key.mods.shift()),
            DOWN => self.nudge(0, step, key.mods.shift()),
            _ => Reply::None,
        }
    }

    fn nudge(&mut self, dx: i32, dy: i32, resize: bool) -> Reply {
        self.tool.nudge(dx, dy, resize);

        Reply::Redraw
    }

    pub fn pointer(&mut self, event: Pointer) -> Reply {
        let mut feedback = self.feedback;
        let (changed, action) = event.feedback(&mut feedback, |x, y| self.pointer_hit(x, y));
        self.feedback = feedback;

        if let Some(action) = action {
            return self.press(action);
        }

        match event {
            Pointer::Down(x, y) if !self.toolbar().contains(x, y) => {
                self.tool.press(x, y);
                Reply::Redraw
            }
            Pointer::Move(x, y) if self.tool.dragging() => {
                self.tool.motion(x, y);
                Reply::Redraw
            }
            Pointer::Up(..) | Pointer::Leave if self.tool.dragging() => {
                self.tool.release();
                Reply::Redraw
            }
            _ if changed => Reply::Redraw,
            _ => Reply::None,
        }
    }

    pub fn pointer_hit(&self, x: i32, y: i32) -> PointerHit<Button> {
        if self.tool.dragging() || !self.toolbar().contains(x, y) {
            return self.tool.pointer_hit(x, y);
        }

        self.enabled_button(x, y)
            .map_or(PointerHit::None, PointerHit::Action)
    }

    fn enabled_button(&self, x: i32, y: i32) -> Option<Button> {
        self.button_at(x, y).filter(|button| match button {
            Button::Last => self.last.is_some(),
            Button::Share => !self.tool.too_small(MIN_SIZE),
            Button::Back => true,
        })
    }

    fn button_at(&self, x: i32, y: i32) -> Option<Button> {
        self.buttons()
            .into_iter()
            .find(|(_, rect)| rect.contains(x, y))
            .map(|(button, _)| button)
    }

    fn press(&mut self, button: Button) -> Reply {
        match button {
            Button::Back => Reply::Cancel,
            Button::Share if !self.tool.too_small(MIN_SIZE) => Reply::Share,
            Button::Last => {
                if let Some(last) = self.last {
                    self.tool.set(last);
                }

                Reply::Redraw
            }
            Button::Share => Reply::None,
        }
    }

    /// Writes the scrim into a cleared buffer.
    pub fn paint_scrim(&self, pixels: &mut [u32], scale: Scale, scrim: Rgba) {
        let hole = self.tool.rect().map(|rect| rect.scaled(scale));

        stilra_ui::wash_outside(pixels, scale.physical(self.width), hole, scrim);
    }

    /// Draws the tool and toolbar over the scrim.
    pub fn paint(&self, painter: &mut Painter<'_>, now: u64) {
        let small = self.tool.rect().is_some() && self.tool.too_small(MIN_SIZE);
        let theme = painter.theme;

        if let Some(rect) = self.tool.rect() {
            let bounds = Rect::new(0, 0, self.width, self.height);

            CropFrame::new(bounds, rect)
                .resizable(true)
                .thirds(self.tool.dragging())
                .color(small.then_some(theme.danger))
                .readout(rect, None)
                .paint(&mut painter.brush());
        }

        if small {
            let notice = format!("Too small · min {MIN_SIZE} × {MIN_SIZE}");
            let width = painter.text.measure(&notice, NOTICE) + 24;
            let at = Rect::new(0, 0, self.width, self.height).place(width, 28, 0.5, 0.05);

            Badge::new(at, &notice)
                .glass()
                .ink(theme.danger)
                .style(SMALL)
                .paint(&mut painter.brush());
        }

        let bar = self.toolbar();

        painter.dialog(bar);

        for (button, rect) in self.buttons() {
            let (label, kind, disabled) = match button {
                Button::Last => ("Last", Kind::Secondary, self.last.is_none()),
                Button::Back if self.back => ("Back", Kind::Secondary, false),
                Button::Back => ("Cancel", Kind::Secondary, false),
                Button::Share => ("Share region", Kind::Primary, self.tool.too_small(MIN_SIZE)),
            };

            painter.button_feedback(
                rect,
                label,
                kind,
                State {
                    disabled,
                    ..State::default()
                },
                self.feedback.amount(button, now),
            );
        }

        let hint = "Esc back   Enter share   Arrows nudge   Shift resize";

        painter.label(hint, SMALL, bar.x + 12, bar.y - 22, theme.text2);
    }
}
