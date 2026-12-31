//! Screenshot editor toolbar layout, hit-testing, controls, and painting.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

use screenshot_annotations::{Point, Tool};
use stilra_ui::{
    Rect, Text,
    widgets::{Button, Dropdown, SettingsPopover, Toolbar as Frame},
};

mod context;
mod controls;
mod layout;
mod paint;
#[cfg(test)]
mod tests;

pub use context::COLORS;
use context::Context;
pub use controls::{Action, Controls, Mode, OptionsMenu, Stage};
pub use paint::Style;

const SIZE: i32 = Frame::ITEM;
const GAP: i32 = Frame::GAP;
const TOOL_GROUP: i32 = 320;
const HISTORY_GROUP: i32 = 64;
const EXPORT_GROUP: i32 = 160;
const EDITOR_WIDTH: i32 = 16 + TOOL_GROUP + GAP + HISTORY_GROUP + GAP + EXPORT_GROUP;
/// Maximum toolbar items: 3 modes + options + 10 tools + 2 history + 3 export + 3 settings + 3 delays.
const MAX_ITEMS: usize = 25;
pub const DELAYS: [u8; 3] = [0, 3, 5];
const DELAY_LABELS: [&str; 3] = ["None", "3 seconds", "5 seconds"];
const MODES: [Mode; 3] = [Mode::Region, Mode::Window, Mode::Output];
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

pub struct Toolbar {
    items: [(Rect, Action); MAX_ITEMS],
    item_count: usize,
    bounds: Rect,
    panel: Rect,
    frame: Frame,
    bar: Rect,
    mode_widths: [i32; 3],
    editor_bar: Option<Rect>,
    popup: Option<SettingsPopover>,
    delay: Option<Dropdown>,
    context: Option<Context>,
    dividers: [Option<Rect>; 3],
}

impl Toolbar {
    #[inline]
    pub(crate) fn items(&self) -> &[(Rect, Action)] {
        &self.items[..self.item_count]
    }

    #[inline]
    pub(crate) fn push_item(&mut self, rect: Rect, action: Action) {
        if self.item_count < MAX_ITEMS {
            self.items[self.item_count] = (rect, action);
            self.item_count += 1;
        }
    }

    #[inline]
    pub fn readout_obstruction(&self) -> Rect {
        self.popup
            .map_or(self.panel, |popup| self.panel.union(popup.area()))
    }

    /// Everything `paint` draws while its options are closed: shadows, the style row and
    /// tooltips above the items included. Nothing while they are open.
    #[inline]
    pub fn extent(&self) -> Option<Rect> {
        /// Tooltips are wider than their items; none is wider than this on either side.
        const ASIDE: i32 = 160;
        const ABOVE: i32 = 56;

        if self.popup.is_some() {
            return None;
        }
        let area = match self.context {
            Some(context) => self.panel.union(context.area()),
            None => self.panel,
        };

        Some(Rect::from_edges(
            area.x - ASIDE,
            area.y - ABOVE,
            area.right() + ASIDE,
            area.bottom() + ABOVE,
        ))
    }

    pub fn measure_modes(text: &mut Text) -> [i32; 3] {
        MODES.map(|mode| Button::toolbar_icon_width(text, Action::Mode(mode).info().label))
    }

    #[inline]
    pub fn new(bounds: Rect, controls: Controls, tool: Tool, mode_widths: [i32; 3]) -> Self {
        let mut bar = Self::bar(bounds, mode_widths);
        let editor_bar = controls.editing().then(|| Self::editor_bar(bounds, bar));

        if let Some(editor) = editor_bar {
            bar.y -= editor.height - 8;
        }

        let panel = editor_bar.map_or(bar, |editor| bar.union(editor));
        let frame = Frame::new(Self::surface_rows(bar, editor_bar));
        let mut toolbar = Self {
            items: [(Rect::default(), Action::Options); MAX_ITEMS],
            item_count: 0,
            bounds,
            panel,
            frame,
            bar,
            mode_widths,
            editor_bar,
            popup: None,
            delay: None,
            context: None,
            dividers: [None; 3],
        };

        toolbar.actions(controls, tool);
        toolbar.selection(controls);

        toolbar
    }

    fn bar(bounds: Rect, mode_widths: [i32; 3]) -> Rect {
        Frame::bar(
            bounds,
            16 + mode_widths.into_iter().sum::<i32>() + 8 + GAP + SIZE,
        )
    }

    fn editor_bar(bounds: Rect, bar: Rect) -> Rect {
        let compact = bounds.width < EDITOR_WIDTH + 32;

        let width = if compact {
            TOOL_GROUP + 16
        } else {
            EDITOR_WIDTH
        };
        let width = width.min(bounds.width);
        let height = if compact { 88 } else { 48 };

        Rect::new(
            bar.center().0 - width / 2,
            bar.bottom() - height,
            width,
            height,
        )
    }

    fn surface_rows(bar: Rect, editor: Option<Rect>) -> [Rect; 3] {
        let Some(editor) = editor else {
            return [bar, Rect::default(), Rect::default()];
        };

        if editor.height == bar.height {
            return [bar, editor, Rect::default()];
        }

        let history_width = HISTORY_GROUP + GAP + EXPORT_GROUP + 16;

        [
            bar,
            Rect::new(editor.x, editor.y, editor.width, bar.height),
            Rect::new(
                editor.center().0 - history_width / 2,
                editor.bottom() - bar.height,
                history_width,
                bar.height,
            ),
        ]
    }

    fn options_button(bar: Rect) -> Rect {
        let row = Frame::row(bar);
        Rect::new(row.right() - SIZE, row.y, SIZE, SIZE)
    }

    fn options(bar: Rect, bounds: Rect) -> SettingsPopover {
        let width = 288.min(bar.width);
        let trigger = Self::options_button(bar);
        let anchor = Rect::new(trigger.right() - width, bar.y, width, 0);

        SettingsPopover::leading(anchor, bounds, 3, width).label_inset(12)
    }

    fn delay_field(popup: SettingsPopover, bounds: Rect) -> Dropdown {
        popup.dropdown(0, DELAYS.len(), bounds)
    }

    #[inline]
    pub fn may_hit(bounds: Rect, controls: Controls, mode_widths: [i32; 3], (x, y): Point) -> bool {
        let mut bar = Self::bar(bounds, mode_widths);

        if controls.editing() {
            let editor = Self::editor_bar(bounds, bar);

            if controls.style || editor.contains(x, y) {
                return true;
            }

            bar.y -= editor.height - 8;
        }

        if bar.contains(x, y) {
            return true;
        }

        if controls.options == OptionsMenu::Closed {
            return false;
        }

        let popup = Self::options(bar, bounds);

        popup.area().contains(x, y)
            || controls.options == OptionsMenu::Delay
                && Self::delay_field(popup, bounds)
                    .menu_area()
                    .is_some_and(|area| area.contains(x, y))
    }

    fn selection(&mut self, controls: Controls) {
        if controls.options == OptionsMenu::Closed {
            return;
        }

        let popup = Self::options(self.bar, self.bounds);
        self.popup = Some(popup);

        for (index, action) in [Action::Delay, Action::Pointer, Action::Destination]
            .into_iter()
            .enumerate()
        {
            self.push_item(popup.row(index as i32), action);
        }

        if controls.options == OptionsMenu::Delay {
            let delay = Self::delay_field(popup, self.bounds);
            self.delay = Some(delay);
            for (index, area) in delay.options(0) {
                self.push_item(area, Action::ChooseDelay(index));
            }
        }
    }

    #[inline]
    pub fn hit(&self, point: Point) -> Option<(usize, Action)> {
        if let Some(action) = self.context.and_then(|context| context.hit(point)) {
            return Some((self.index(action)?, action));
        }

        let in_delay = self
            .delay
            .and_then(Dropdown::menu_area)
            .is_some_and(|area| area.contains(point.0, point.1));

        self.items()
            .iter()
            .enumerate()
            .find_map(|(index, (rect, action))| {
                (rect.contains(point.0, point.1)
                    && in_delay == matches!(action, Action::ChooseDelay(_)))
                .then_some((index, *action))
            })
    }

    #[inline]
    pub fn covers(&self, (x, y): Point) -> bool {
        self.frame.covers(x, y)
            || self.popup.is_some_and(|popup| popup.area().contains(x, y))
            || self
                .delay
                .and_then(Dropdown::menu_area)
                .is_some_and(|area| area.contains(x, y))
            || self
                .context
                .is_some_and(|context| context.area().contains(x, y))
    }

    pub fn at(&self, index: usize) -> Option<Action> {
        self.actions_in_order().nth(index)
    }

    pub fn index(&self, action: Action) -> Option<usize> {
        self.actions_in_order().position(|item| item == action)
    }

    pub fn len(&self) -> usize {
        self.actions_in_order().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn actions_in_order(&self) -> impl Iterator<Item = Action> + '_ {
        self.items()
            .iter()
            .map(|(_, action)| *action)
            .chain(self.context.into_iter().flat_map(Context::actions))
    }
}
