use screenshot_annotations::{Point, Tool};
use stilra_ui::{
    Brush, IconKind, Rect, Rgba,
    interact::State,
    text::Style as TextStyle,
    widgets::{Button, SettingsPopover, Slider},
};

use crate::{Action, Mode, Style};

pub const COLORS: [Rgba; 6] = [
    Rgba::new(245, 165, 36, 255),
    Rgba::new(242, 85, 90, 255),
    Rgba::new(76, 195, 138, 255),
    Rgba::new(68, 164, 218, 255),
    Rgba::new(236, 238, 242, 255),
    Rgba::BLACK,
];

#[derive(Clone, Copy)]
pub(crate) struct Context {
    area: Rect,
    effect: bool,
}

impl Context {
    pub fn new(anchor: Rect, bar: Rect, bounds: Rect, effect: bool) -> Self {
        let width = 232.min(bounds.width);
        let height = if effect { 36 } else { 70 };
        let x = (anchor.x + (anchor.width - width) / 2).clamp(bounds.x, bounds.right() - width);

        Self {
            area: Rect::new(x, (bar.y - height - 7).max(bounds.y), width, height),
            effect,
        }
    }

    pub fn area(self) -> Rect {
        self.area
    }

    fn row(self, y: i32) -> Rect {
        Rect::new(self.area.x + 10, self.area.y + y, self.area.width - 20, 20)
    }

    fn track(row: Rect) -> Rect {
        Rect::new(row.x + 49, row.y + 8, (row.width - 86).max(1), 4)
    }

    fn swatch(index: usize, row: Rect) -> Rect {
        let track = Self::track(row);
        let count = COLORS.len() as i32;
        let width = 14.min(track.width / count).max(1);
        let left = track.x + index as i32 * (track.width - width) / (count - 1);

        Rect::new(left, row.y, width, row.height)
    }

    pub fn actions(self) -> impl Iterator<Item = Action> {
        (0..if self.effect { 0 } else { COLORS.len() })
            .map(Action::Color)
            .chain((1..=12).map(Action::Width))
    }

    pub fn hit(self, (x, y): Point) -> Option<Action> {
        if !self.effect {
            let row = self.row(8);

            if let Some(index) =
                (0..COLORS.len()).find(|&index| Self::swatch(index, row).contains(x, y))
            {
                return Some(Action::Color(index));
            }
        }

        let row = self.row(if self.effect { 8 } else { 42 });
        let track = Self::track(row);
        let target = Rect::new(track.x - 6, row.y, track.width + 12, row.height);

        target
            .contains(x, y)
            .then(|| Action::Width(1 + (i32::from(Slider::percent_at(track, x)) * 11 + 50) / 100))
    }

    pub fn paint<F: Fn(Action) -> f32>(
        self,
        brush: &mut Brush,
        model: &Style<'_, F>,
        focus: Option<Action>,
    ) {
        SettingsPopover::panel(self.area).paint(brush);
        let style = TextStyle::new(12, 550);

        if !self.effect {
            let row = self.row(8);
            brush.label_left("Color", style, row, brush.theme.text2);

            for (index, color) in COLORS.into_iter().enumerate() {
                let area = Self::swatch(index, row);
                Button::swatch(area, color)
                    .toolbar_feedback((model.feedback)(Action::Color(index)), 0.0)
                    .paint(
                        brush,
                        State {
                            selected: color == model.color,
                            focus: focus == Some(Action::Color(index)),
                            ..State::default()
                        },
                    );
            }
        }

        let row = self.row(if self.effect { 8 } else { 42 });
        let track = Self::track(row);
        brush.label_left(
            if self.effect { "Strength" } else { "Width" },
            style,
            row,
            brush.theme.text2,
        );
        Slider::new(track, ((model.width - 1) * 100 / 11) as u16)
            .knob(14)
            .paint(brush);
        if let Some(Action::Width(width)) = focus {
            let x = track.x + (width - 1) * track.width / 11;
            brush.focus_ring(Rect::new(x - 7, track.y - 5, 14, 14), 7);
        }

        let mut buf = [0u8; 20];
        let label = format_width(&mut buf, model.width, self.effect);
        let scale = brush.painter.scale();
        let width = scale.logical_ceil(brush.text.measure(label, style.scaled(scale)));
        let value = Rect::new(row.right() - width, row.y, width, row.height);
        brush.caption(label, style, value, brush.theme.text1);
    }
}

fn format_width(buf: &mut [u8; 20], width: i32, effect: bool) -> &str {
    use std::io::Write;
    let mut cursor = std::io::Cursor::new(&mut buf[..]);
    let written = if effect {
        write!(cursor, "{width}")
    } else {
        write!(cursor, "{width} px")
    };

    let len = if written.is_ok() {
        cursor.position() as usize
    } else {
        0
    };
    std::str::from_utf8(&buf[..len]).unwrap_or("")
}

pub(crate) struct Info {
    pub label: &'static str,
    pub icon: Option<IconKind>,
    pub hint: bool,
}

impl Action {
    pub(crate) fn info(self) -> Info {
        use IconKind as Icon;

        let (label, icon) = match self {
            Self::Mode(Mode::Region) => ("Region", Some(Icon::Expand)),
            Self::Mode(Mode::Window) => ("Window", Some(Icon::Window)),
            Self::Mode(Mode::Output) => ("Fullscreen", Some(Icon::Monitor)),
            Self::Options => ("Capture options", Some(Icon::Gear)),
            Self::Tool(tool) => {
                let (label, icon) = match tool {
                    Tool::Select => ("Select", Icon::Pointer),
                    Tool::Arrow => ("Arrow", Icon::ArrowUpRight),
                    Tool::Rectangle => ("Rectangle", Icon::Rectangle),
                    Tool::Ellipse => ("Ellipse", Icon::Ellipse),
                    Tool::Pen => ("Pen", Icon::Pen),
                    Tool::Highlighter => ("Highlighter", Icon::Highlighter),
                    Tool::Text => ("Text", Icon::Text),
                    Tool::Blur => ("Blur", Icon::Droplet),
                    Tool::Pixelate => ("Pixelate", Icon::Pixelate),
                };

                (label, Some(icon))
            }
            Self::Crop => ("Crop", Some(Icon::Crop)),
            Self::Undo => ("Undo  Ctrl+Z", Some(Icon::Undo)),
            Self::Redo => ("Redo  Ctrl+Shift+Z", Some(Icon::Redo)),
            Self::Copy => ("Copy  Ctrl+C", None),
            Self::Save => ("Save  Ctrl+S", None),
            Self::SaveAs => ("Save As  Ctrl+Shift+S", None),
            Self::Delay
            | Self::ChooseDelay(_)
            | Self::Pointer
            | Self::Destination
            | Self::Color(_)
            | Self::Width(_) => unreachable!("popover control"),
        };

        let hint = icon.is_some() && !matches!(self, Self::Mode(_))
            || matches!(self, Self::SaveAs | Self::Copy | Self::Save);

        Info { label, icon, hint }
    }
}
