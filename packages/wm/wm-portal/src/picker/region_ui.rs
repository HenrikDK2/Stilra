//! Region overlay: the generic region tool plus the sharing toolbar.
use super::{
    keys::Reply,
    ui::{
        SMALL,
        input::{Key, Pointer},
        painter::Painter,
    },
};

use stilra_ui::{
    Rect, RegionSelection, Rgba, Scale,
    interact::{PointerFeedback, PointerHit, State},
    text::Style,
    widgets::{Badge, Button, CropFrame, Kind, Toolbar},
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
    pub feedback: PointerFeedback<Control>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Control {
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
        Toolbar::bar(Rect::new(0, 0, self.width, self.height), 520)
    }

    fn buttons(&self) -> [(Control, Rect); 3] {
        let row = Toolbar::row(self.toolbar());
        let item = |x, width| Rect::new(x, row.y, width, Toolbar::ITEM);

        [
            (Control::Last, item(row.x, 80)),
            (Control::Back, item(row.right() - 150 - 8 - 110, 110)),
            (Control::Share, item(row.right() - 150, 150)),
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

    pub fn pointer_hit(&self, x: i32, y: i32) -> PointerHit<Control> {
        if self.tool.dragging() || !self.toolbar().contains(x, y) {
            return self.tool.pointer_hit(x, y);
        }

        self.enabled_button(x, y)
            .map_or(PointerHit::None, PointerHit::Action)
    }

    fn enabled_button(&self, x: i32, y: i32) -> Option<Control> {
        self.button_at(x, y).filter(|button| match button {
            Control::Last => self.last.is_some(),
            Control::Share => !self.tool.too_small(MIN_SIZE),
            Control::Back => true,
        })
    }

    fn button_at(&self, x: i32, y: i32) -> Option<Control> {
        self.buttons()
            .into_iter()
            .find(|(_, rect)| rect.contains(x, y))
            .map(|(button, _)| button)
    }

    fn press(&mut self, button: Control) -> Reply {
        match button {
            Control::Back => Reply::Cancel,
            Control::Share if !self.tool.too_small(MIN_SIZE) => Reply::Share,
            Control::Last => {
                if let Some(last) = self.last {
                    self.tool.set(last);
                }

                Reply::Redraw
            }
            Control::Share => Reply::None,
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

        Toolbar::new([bar, Rect::default(), Rect::default()]).paint(&mut painter.brush());

        for (button, rect) in self.buttons() {
            let (label, kind, disabled) = match button {
                Control::Last => ("Last", Kind::Secondary, self.last.is_none()),
                Control::Back if self.back => ("Back", Kind::Secondary, false),
                Control::Back => ("Cancel", Kind::Secondary, false),
                Control::Share => ("Share region", Kind::Primary, self.tool.too_small(MIN_SIZE)),
            };

            Button::new(rect, label)
                .kind(kind)
                .pointer_tint(self.feedback.amount(button, now))
                .paint(
                    &mut painter.brush(),
                    State {
                        disabled,
                        ..State::default()
                    },
                );
        }

        let hint = "Esc back   Enter share   Arrows nudge   Shift resize";

        Toolbar::hint(&mut painter.brush(), bar, hint, SMALL);
    }
}
