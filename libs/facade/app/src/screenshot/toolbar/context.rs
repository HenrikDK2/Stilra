use std::borrow::Cow;

use stilra_ui::{
    Brush, IconKind, Rect, Rgba,
    interact::State,
    text::Style as TextStyle,
    widgets::{Slider, ToolbarButton},
};

use super::{Action, Mode, Point, Style, Tool};

pub(in crate::screenshot) const COLORS: [Rgba; 6] = [
    Rgba::new(245, 165, 36, 255),
    Rgba::new(242, 85, 90, 255),
    Rgba::new(76, 195, 138, 255),
    Rgba::new(68, 164, 218, 255),
    Rgba::new(236, 238, 242, 255),
    Rgba::BLACK,
];

#[derive(Clone, Copy)]
pub(super) struct Context {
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

    pub fn paint(self, brush: &mut Brush, model: &Style) {
        brush.popover(self.area, 10, false);
        let style = TextStyle::new(12, 550);

        if !self.effect {
            let row = self.row(8);
            brush.label_left("Color", style, row, brush.theme.text2);

            for (index, color) in COLORS.into_iter().enumerate() {
                let area = Self::swatch(index, row);
                ToolbarButton::color_chip(
                    brush,
                    area,
                    color,
                    State {
                        hover: model.pointer.is_some_and(|(x, y)| area.contains(x, y)),
                        selected: color == model.color,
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
        let label = if self.effect {
            format!("{}", model.width)
        } else {
            format!("{} px", model.width)
        };
        let scale = brush.painter.scale();
        let width = scale.logical_ceil(brush.text.measure(&label, style.scaled(scale)));
        let value = Rect::new(row.right() - width, row.y, width, row.height);
        brush.caption(&label, style, value, brush.theme.text1);
    }
}

pub(super) struct Info {
    pub label: Cow<'static, str>,
    pub icon: Option<IconKind>,
    pub hint: bool,
}

impl Action {
    pub(super) fn info(self, model: &Style) -> Info {
        use IconKind as Icon;

        let (label, icon) = match self {
            Self::Mode(mode) => (
                match mode {
                    Mode::Region => "Region",
                    Mode::Window => "Window",
                    Mode::Output => "Screen",
                },
                None,
            ),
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
            Self::Capture => ("Capture", None),
            Self::Options => ("Options", None),
            Self::Delay if model.controls.delay == 0 => ("Delay · None", None),
            Self::Delay => {
                return Info {
                    label: format!("Delay · {} s", model.controls.delay).into(),
                    icon: None,
                    hint: false,
                };
            }
            Self::Pointer => (
                if model.controls.pointer {
                    "Cursor · On"
                } else {
                    "Cursor · Off"
                },
                None,
            ),
            Self::Destination => ("Save location…", None),
            Self::Color(_) | Self::Width(_) => unreachable!("context control"),
        };

        let hint = icon.is_some()
            || matches!(self, Self::Mode(_) | Self::SaveAs | Self::Copy | Self::Save);

        Info {
            label: label.into(),
            icon,
            hint,
        }
    }
}
