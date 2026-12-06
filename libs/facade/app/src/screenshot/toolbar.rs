use stilra_ui::{IconKind, Rect, Rgba, widgets::IconSegmented};

use super::{Mode, Tool, annotations::Point};

mod context;
mod paint;
pub(super) use context::COLORS;
use context::Context;

const SIZE: i32 = 31;
const MODES: [Mode; 3] = [Mode::Region, Mode::Window, Mode::Output];
const MODE_ICONS: [IconKind; 3] = [IconKind::Expand, IconKind::Floating, IconKind::Monitor];
const TOOLS: [Action; 10] = [
    Action::Tool(Tool::Select),
    Action::Crop,
    Action::Tool(Tool::Rectangle),
    Action::Tool(Tool::Ellipse),
    Action::Tool(Tool::Arrow),
    Action::Tool(Tool::Pen),
    Action::Tool(Tool::Highlighter),
    Action::Tool(Tool::Text),
    Action::Tool(Tool::Blur),
    Action::Tool(Tool::Pixelate),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Mode(Mode),
    Tool(Tool),
    Crop,
    Color(usize),
    Width(i32),
    Undo,
    Redo,
    Copy,
    Save,
    SaveAs,
    Capture,
    Options,
    Delay,
    Pointer,
    Destination,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Controls {
    pub stage: Stage,
    pub options: bool,
    pub style: bool,
    pub delay: u8,
    pub pointer: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Stage {
    #[default]
    Selection,
    Annotation,
    Crop,
}

impl Controls {
    pub fn editing(self) -> bool {
        self.stage != Stage::Selection
    }

    pub fn cropping(self) -> bool {
        self.stage == Stage::Crop
    }
}

pub(super) struct Toolbar {
    items: Vec<(Rect, Action)>,
    bounds: Rect,
    bar: Rect,
    popup: Option<Rect>,
    context: Option<Context>,
    mode_area: Rect,
    dividers: [Option<Rect>; 2],
}

impl Toolbar {
    pub fn new(bounds: Rect, controls: Controls, tool: Tool) -> Self {
        let bar = Self::bar(bounds, controls.editing());
        let mut toolbar = Self {
            items: Vec::with_capacity(15),
            bounds,
            bar,
            popup: None,
            context: None,
            mode_area: Rect::default(),
            dividers: [None, None],
        };

        if controls.editing() {
            toolbar.editor(controls, tool);
        } else {
            toolbar.selection(controls);
        }

        toolbar
    }

    fn bar(bounds: Rect, editing: bool) -> Rect {
        let width = if editing { 668 } else { 279 }.min(bounds.width);
        let height = if editing && width < 668 { 84 } else { 51 };

        Rect::new(
            bounds.x + (bounds.width - width) / 2,
            bounds.bottom() - 24 - height,
            width,
            height,
        )
    }

    fn options(bar: Rect) -> Rect {
        Rect::new(bar.right() - 160, bar.y - 143, 160, 136)
    }

    pub fn over_selection(bounds: Rect, controls: Controls, (x, y): Point) -> bool {
        let bar = Self::bar(bounds, false);
        bar.contains(x, y) || controls.options && Self::options(bar).contains(x, y)
    }

    fn selection(&mut self, controls: Controls) {
        let row = self.bar.inset(10);
        let cell = row.width / 8;
        self.mode_area = Rect::new(row.x, row.y, 3 * cell, row.height);

        for (index, mode) in MODES.into_iter().enumerate() {
            self.items.push((
                Rect::new(row.x + index as i32 * cell, row.y, cell, row.height),
                Action::Mode(mode),
            ));
        }

        let x = self.mode_area.right() + 4;
        let width = (row.right() - x - 4) / 2;
        self.items
            .push((Rect::new(x, row.y, width, row.height), Action::Options));
        self.items.push((
            Rect::from_edges(x + width + 4, row.y, row.right(), row.bottom()),
            Action::Capture,
        ));

        if controls.options {
            let popup = Self::options(self.bar);
            self.popup = Some(popup);

            for (index, action) in [Action::Delay, Action::Pointer, Action::Destination]
                .into_iter()
                .enumerate()
            {
                self.items.push((
                    Rect::new(
                        popup.x + 8,
                        popup.y + 8 + index as i32 * 30,
                        popup.width - 16,
                        28,
                    ),
                    action,
                ));
            }
        }
    }

    fn editor(&mut self, controls: Controls, tool: Tool) {
        let compact = self.bar.width < 668;
        let row = self.bar.inset(10);
        let step = (row.width / 10).min(SIZE + 4);
        let cell = (step - 4).max(1);

        for (index, action) in TOOLS.into_iter().enumerate() {
            self.items.push((
                Rect::new(row.x + index as i32 * step, row.y, cell, SIZE),
                action,
            ));
        }

        let mut x = if compact {
            row.right() - 280
        } else {
            row.x + 9 * step + cell + 22
        };
        let y = if compact { row.bottom() - SIZE } else { row.y };
        let history = Rect::new(x, y, SIZE, SIZE);
        self.dividers[0] = (!compact).then_some(Rect::new(x - 11, y, 1, SIZE));
        self.items.push((history, Action::Undo));
        self.items
            .push((Rect::new(x + 35, y, SIZE, SIZE), Action::Redo));
        x += 35 + SIZE + 22;
        self.dividers[1] = Some(Rect::new(x - 11, y, 1, SIZE));
        self.items.push((Rect::new(x, y, 80, SIZE), Action::Copy));
        self.items
            .push((Rect::new(x + 84, y, 77, SIZE), Action::Save));
        self.items
            .push((Rect::new(x + 161, y, SIZE, SIZE), Action::SaveAs));

        if controls.style
            && tool != Tool::Select
            && let Some((anchor, _)) = self
                .items
                .iter()
                .find(|(_, action)| *action == Action::Tool(tool))
        {
            self.context = Some(Context::new(*anchor, self.bar, self.bounds, tool.effect()));
        }
    }

    pub fn hit(&self, point: Point) -> Option<(usize, Action)> {
        if let Some(action) = self.context.and_then(|context| context.hit(point)) {
            return Some((self.items.len(), action));
        }

        if let Some(index) = IconSegmented::new(MODE_ICONS, 0).hit(self.mode_area, point.0, point.1)
        {
            return Some((index, Action::Mode(MODES[index])));
        }

        self.items
            .iter()
            .enumerate()
            .find_map(|(index, (rect, action))| {
                (rect.contains(point.0, point.1) && !matches!(action, Action::Mode(_)))
                    .then_some((index, *action))
            })
    }

    pub fn covers(&self, (x, y): Point) -> bool {
        self.bar.contains(x, y)
            || self.popup.is_some_and(|rect| rect.contains(x, y))
            || self
                .context
                .is_some_and(|context| context.area().contains(x, y))
    }

    pub fn at(&self, index: usize) -> Option<Action> {
        self.items.get(index).map(|(_, action)| *action)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
}

pub(super) struct Style {
    pub mode: Mode,
    pub tool: Tool,
    pub color: Rgba,
    pub width: i32,
    pub pointer: Option<Point>,
    pub focus: Option<usize>,
    pub history: (bool, bool),
    pub controls: Controls,
    pub can_capture: bool,
}
