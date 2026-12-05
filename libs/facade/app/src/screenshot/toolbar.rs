use stilra_ui::{Brush, Rect, Rgba, interact::State, text, widgets::Button};

use super::{Mode, Tool, annotations::Point};

pub(super) const COLORS: [Rgba; 6] = [
    Rgba::opaque(255, 181, 71),
    Rgba::opaque(255, 97, 105),
    Rgba::opaque(94, 210, 149),
    Rgba::opaque(116, 179, 255),
    Rgba::opaque(255, 255, 255),
    Rgba::BLACK,
];
const WIDGET_HEIGHT: i32 = 30;
const GAP: i32 = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Mode(Mode),
    Tool(Tool),
    Color,
    Width,
    Undo,
    Redo,
    Copy,
    Save,
    SaveAs,
}

pub(super) struct Toolbar {
    groups: Vec<(Rect, std::ops::Range<usize>)>,
    items: Vec<(Rect, Action)>,
    bounds: Rect,
}

impl Toolbar {
    pub fn new(bounds: Rect, crop: Option<Rect>) -> Self {
        let mut toolbar = Self {
            groups: Vec::new(),
            items: Vec::new(),
            bounds,
        };

        let modes = [
            (Action::Mode(Mode::Region), 64),
            (Action::Mode(Mode::Window), 70),
            (Action::Mode(Mode::Output), 66),
        ];
        let mode_width = row_width(&modes).min(bounds.width);
        toolbar.group(bounds, (bounds.width - mode_width) / 2, 8, &modes);

        if let Some(crop) = crop {
            let mut tools = [
                (Action::Tool(Tool::Select), 60),
                (Action::Tool(Tool::Arrow), 58),
                (Action::Tool(Tool::Rectangle), 54),
                (Action::Tool(Tool::Ellipse), 62),
                (Action::Tool(Tool::Pen), 44),
                (Action::Tool(Tool::Highlighter), 80),
                (Action::Tool(Tool::Text), 48),
                (Action::Tool(Tool::Blur), 48),
                (Action::Tool(Tool::Pixelate), 66),
                (Action::Color, 58),
                (Action::Width, 86),
                (Action::Undo, 54),
                (Action::Redo, 54),
                (Action::Copy, 58),
                (Action::Save, 58),
            ];

            if bounds.width < 600 {
                for (action, width) in &mut tools {
                    *width = match action {
                        Action::Tool(Tool::Select) | Action::Copy | Action::Save => 48,
                        _ => 34,
                    };
                }
            }

            let width = row_width(&tools).min(bounds.width - 8).max(1);
            let height = rows(width, &tools) * (WIDGET_HEIGHT + GAP) + GAP;
            let x = crop.x.clamp(4, (bounds.width - width - 4).max(4));
            let below = crop.bottom() + 8;
            let above = crop.y - height - 8;
            let bottom = (bounds.bottom() - height - 4).max(0);

            let y = if below <= bottom {
                below
            } else if above >= 48 {
                above
            } else {
                bottom
            };
            toolbar.group(Rect::new(0, 0, width, bounds.height), x, y, &tools);
        }

        toolbar
    }

    fn group(&mut self, bounds: Rect, x: i32, y: i32, commands: &[(Action, i32)]) {
        let width = row_width(commands).min(bounds.width).max(1);
        let start = self.items.len();
        let mut left = GAP;
        let mut top = GAP;

        for &(command, wanted) in commands {
            let item_width = wanted.min((width - GAP * 2).max(1));

            if left > GAP && left + item_width + GAP > width {
                left = GAP;
                top += WIDGET_HEIGHT + GAP;
            }

            self.items.push((
                Rect::new(x + left, y + top, item_width, WIDGET_HEIGHT),
                command,
            ));
            left += item_width + GAP;
        }

        self.groups.push((
            Rect::new(x, y, width, top + WIDGET_HEIGHT + GAP),
            start..self.items.len(),
        ));
    }

    pub fn hit(&self, point: Point) -> Option<(usize, Action)> {
        self.items
            .iter()
            .enumerate()
            .find(|(_, (rect, _))| rect.contains(point.0, point.1))
            .map(|(index, (_, action))| (index, *action))
    }

    pub fn covers(&self, point: Point) -> bool {
        self.groups
            .iter()
            .any(|(rect, _)| rect.contains(point.0, point.1))
    }

    pub fn at(&self, index: usize) -> Option<Action> {
        self.items.get(index).map(|(_, action)| *action)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn paint(&self, brush: &mut Brush, model: Style) {
        let mut tooltip = None;

        for (frame, range) in &self.groups {
            brush.popover(*frame, 10, true);

            for index in range.clone() {
                let (rect, action) = self.items[index];
                let (label, selected, disabled) = action.appearance(&model);

                let short = if rect.width <= 34 {
                    action.short(&label)
                } else {
                    &label
                };
                let hovered = model.pointer.is_some_and(|(x, y)| rect.contains(x, y));
                let mut button = Button::new(rect, short).radius(6);

                if hovered && short != label {
                    tooltip = Some((*frame, rect, label.clone()));
                }

                if action == Action::Save || selected {
                    button = button.primary();
                }

                button.paint(
                    brush,
                    State {
                        hover: hovered,
                        focus: model.focus == Some(index),
                        selected,
                        disabled,
                        ..State::default()
                    },
                );

                if action == Action::Color && !disabled {
                    brush
                        .painter
                        .fill(Rect::new(rect.x + 5, rect.y + 6, 8, 8), 4, model.color);
                }
            }
        }

        if let Some((frame, rect, label)) = tooltip {
            let width = self.bounds.width.min(108);
            let area = Rect::new(
                rect.x.min(self.bounds.right() - width),
                (frame.y - 27).max(self.bounds.y),
                width,
                23,
            );
            brush.popover(area, 5, true);
            brush.label(&label, text::Style::new(12, 550), area, brush.theme.text1);
        }
    }
}

fn row_width(commands: &[(Action, i32)]) -> i32 {
    commands.iter().map(|(_, width)| width + GAP).sum::<i32>() + GAP
}

fn rows(width: i32, commands: &[(Action, i32)]) -> i32 {
    let mut left = GAP;
    let mut rows = 1;

    for &(_, item) in commands {
        if left > GAP && left + item + GAP > width {
            left = GAP;
            rows += 1;
        }

        left += item + GAP;
    }

    rows
}

pub(super) struct Style {
    pub mode: Mode,
    pub tool: Tool,
    pub color: Rgba,
    pub width: i32,
    pub pointer: Option<Point>,
    pub focus: Option<usize>,
    pub history: (bool, bool),
    pub selected_tool: Option<Tool>,
}

impl Action {
    fn short(self, full: &str) -> &str {
        match self {
            Self::Tool(Tool::Arrow) => "→",
            Self::Tool(Tool::Rectangle) => "□",
            Self::Tool(Tool::Ellipse) => "○",
            Self::Tool(Tool::Highlighter) => "Hi",
            Self::Tool(Tool::Text) => "T",
            Self::Tool(Tool::Pixelate) => "Pix",
            Self::Color => "●",
            Self::Width => "±",
            Self::Undo => "↶",
            Self::Redo => "↷",
            _ => full,
        }
    }

    fn appearance(self, model: &Style) -> (String, bool, bool) {
        let effect = model.selected_tool.unwrap_or(model.tool).effect();

        let (label, selected, disabled) = match self {
            Self::Mode(mode) => (
                match mode {
                    Mode::Region => "Region",
                    Mode::Window => "Window",
                    Mode::Output => "Output",
                },
                mode == model.mode,
                false,
            ),
            Self::Tool(tool) => (
                match tool {
                    Tool::Select => "Move",
                    Tool::Arrow => "Arrow",
                    Tool::Rectangle => "Rect",
                    Tool::Ellipse => "Ellipse",
                    Tool::Pen => "Pen",
                    Tool::Highlighter => "Highlight",
                    Tool::Text => "Text",
                    Tool::Blur => "Blur",
                    Tool::Pixelate => "Pixelate",
                },
                tool == model.tool,
                false,
            ),
            Self::Color => ("Color", false, effect),
            Self::Width => {
                let label = if effect { "Strength" } else { "Width" };
                return (format!("{label} {}", model.width), false, false);
            }
            Self::Undo => ("Undo", false, !model.history.0),
            Self::Redo => ("Redo", false, !model.history.1),
            Self::Copy => ("Copy", false, false),
            Self::Save => ("Save", false, false),
            Self::SaveAs => ("Save As…", false, false),
        };

        (label.into(), selected, disabled)
    }
}
