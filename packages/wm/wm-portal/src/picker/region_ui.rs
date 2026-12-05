//! Region overlay: the generic region tool plus the sharing toolbar.
use super::{
    keys::Reply,
    ui::{
        input::{Key, Pointer},
        painter::{Painter, State},
        region::{MIN_SIZE, scrim_outside},
        widgets::{Kind, SMALL},
    },
};

use stilra_ui::{Rect, RegionSelection, Rgba, Scale, text::Style};

use stilra_keymap::keysyms::{DOWN, ESCAPE, KP_ENTER, LEFT, RETURN, RIGHT, UP};

const NOTICE: Style = Style::new(12, 600);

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
    hover: Option<Button>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Button {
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
            hover: None,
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
        match event {
            Pointer::Down(x, y) => {
                if let Some(button) = self.button_at(x, y) {
                    return self.press(button);
                }

                self.tool.press(x, y);
                Reply::Redraw
            }
            Pointer::Move(x, y) => {
                self.hover = self.button_at(x, y);
                self.tool.motion(x, y);
                Reply::Redraw
            }
            Pointer::Up(..) => {
                self.tool.release();
                Reply::Redraw
            }
            _ => Reply::None,
        }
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

        scrim_outside(pixels, scale.physical(self.width), hole, scrim);
    }

    /// Draws the tool and toolbar over the scrim.
    pub fn paint(&self, painter: &mut Painter<'_>) {
        let readout = match self.tool.rect() {
            Some(rect) => format!("{} × {}", rect.width, rect.height),
            None => "Drag to select".into(),
        };

        let small = self.tool.rect().is_some() && self.tool.too_small(MIN_SIZE);
        let theme = painter.theme;

        painter.region(&self.tool, &readout);

        if small {
            let notice = format!("Too small · min {MIN_SIZE} × {MIN_SIZE}");
            let width = painter.text.measure(&notice, NOTICE) + 24;
            let at = Rect::new(0, 0, self.width, self.height).place(width, 28, 0.5, 0.05);

            painter.chip(at, &notice, theme.danger);
        }

        let bar = self.toolbar();

        painter.dialog(bar);

        for (button, rect) in self.buttons() {
            let hover = self.hover == Some(button);

            match button {
                Button::Last => painter.button(
                    rect,
                    "Last",
                    Kind::Secondary,
                    State {
                        hover,
                        disabled: self.last.is_none(),
                        ..State::default()
                    },
                ),
                Button::Back => {
                    let label = if self.back { "Back" } else { "Cancel" };

                    painter.button(
                        rect,
                        label,
                        Kind::Secondary,
                        State {
                            hover,
                            ..State::default()
                        },
                    );
                }
                Button::Share => painter.button(
                    rect,
                    "Share region",
                    Kind::Primary,
                    State {
                        hover,
                        disabled: self.tool.too_small(MIN_SIZE),
                        ..State::default()
                    },
                ),
            }
        }

        let hint = "Esc back   Enter share   Arrows nudge   Shift resize";

        painter.label(hint, SMALL, bar.x + 12, bar.y - 22, theme.text2);
    }
}
