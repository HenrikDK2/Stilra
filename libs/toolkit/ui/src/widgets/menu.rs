use super::{Brush, Row, Slider, Toggle};
use crate::{Rect, ViewportGrid, interact::State};

mod actions;
use actions::ActionRows;

/// One menu control and its current value.
#[derive(Clone, Copy)]
pub enum MenuItem<'a> {
    Row(&'a str),
    Label(&'a str),
    Disabled(&'a str),
    Toggle(&'a str, bool),
    Slider(&'a str, u8),
}

/// Result of a key or click. Changes carry the index of the declared item.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuAction {
    Keep,
    Redraw,
    Close,
    Activate(usize),
    Toggle(usize, bool),
    Slide(usize, u8),
}

/// Focus, scroll, input and layout for a borrowed list of menu items.
///
/// ```
/// use stilra_ui::widgets::{Menu, MenuAction, MenuItem};
/// let mut menu = Menu::default();
/// let items = [MenuItem::Toggle("Microphone", false)];
/// assert_eq!(menu.key(28, &items), MenuAction::Toggle(0, true));
/// ```
#[derive(Default)]
pub struct Menu {
    focus: usize,
    scroll: i32,
    hover: Option<usize>,
    action_rows: ActionRows,
}

const ROW_HEIGHT: i32 = 32;
const KEY_ESCAPE: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
const KEY_HOME: u32 = 102;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_END: u32 = 107;
const KEY_DOWN: u32 = 108;

impl Menu {
    pub fn key(&mut self, code: u32, items: &[MenuItem<'_>]) -> MenuAction {
        self.key_indexed(code, items.len(), |index| items[index])
    }

    /// Handle a key using rows borrowed directly from a model.
    pub fn key_indexed<'a>(
        &mut self,
        code: u32,
        count: usize,
        item: impl Fn(usize) -> MenuItem<'a>,
    ) -> MenuAction {
        if code == KEY_ESCAPE {
            return MenuAction::Close;
        }

        let Some(last) = count.checked_sub(1) else {
            return MenuAction::Keep;
        };

        self.focus = self.focus.min(last);

        match code {
            KEY_UP => self.focus = self.focus.saturating_sub(1),
            KEY_DOWN => self.focus = (self.focus + 1).min(last),
            KEY_HOME => self.focus = 0,
            KEY_END => self.focus = last,
            KEY_ENTER | KEY_SPACE => return self.activate(item(self.focus)),
            KEY_LEFT | KEY_RIGHT => {
                if let MenuItem::Slider(_, percent) = item(self.focus) {
                    let delta = if code == KEY_LEFT { -1 } else { 1 };
                    return MenuAction::Slide(
                        self.focus,
                        percent.min(100).saturating_add_signed(delta).min(100),
                    );
                }

                return MenuAction::Keep;
            }
            _ => return MenuAction::Keep,
        }

        MenuAction::Redraw
    }

    fn activate(&self, item: MenuItem) -> MenuAction {
        match item {
            MenuItem::Toggle(_, on) => MenuAction::Toggle(self.focus, !on),
            MenuItem::Row(_) => MenuAction::Activate(self.focus),
            MenuItem::Slider(_, _) | MenuItem::Label(_) | MenuItem::Disabled(_) => MenuAction::Keep,
        }
    }

    fn track(row: Rect) -> Rect {
        row.place((row.width / 2).min(96), 4, 1., 0.5)
    }

    pub fn item_at(&self, area: Rect, x: i32, y: i32) -> Option<usize> {
        area.contains(x, y)
            .then(|| ((y - area.y + self.scroll) / ROW_HEIGHT) as usize)
    }

    pub fn click(&mut self, area: Rect, items: &[MenuItem], x: i32, y: i32) -> MenuAction {
        let Some((index, item)) = self
            .item_at(area, x, y)
            .and_then(|index| items.get(index).map(|&item| (index, item)))
        else {
            return MenuAction::Keep;
        };

        self.focus = index;

        if let MenuItem::Slider(_, _) = item {
            return MenuAction::Slide(index, Slider::percent_at(Self::track(area), x));
        }

        self.activate(item)
    }

    pub fn paint(&mut self, brush: &mut Brush, area: Rect, items: &[MenuItem<'_>]) {
        self.paint_indexed(brush, area, items.len(), |index| items[index]);
    }

    /// Paint a popover surface, optionally outlined for a standalone popup.
    pub fn paint_card(brush: &mut Brush, area: Rect, border: bool) {
        brush.painter.fill(area, 14, brush.theme.popover);

        if border {
            brush.painter.ring(area, 14, 1, brush.theme.border);
        }
    }

    /// Paint visible rows directly from a model, with the same focus and scroll as slices.
    pub fn paint_indexed<'a>(
        &mut self,
        brush: &mut Brush,
        area: Rect,
        count: usize,
        item: impl Fn(usize) -> MenuItem<'a>,
    ) {
        let grid = ViewportGrid::in_rect(area).row_height(ROW_HEIGHT);
        self.focus = self.focus.min(count.saturating_sub(1));
        self.scroll = grid
            .reveal(self.focus, self.scroll)
            .clamp(0, grid.max_scroll(count));

        for index in grid.visible(count, self.scroll) {
            let row = grid.cell(index, self.scroll).intersection(area);
            let item = item(index);
            let state = State {
                focus: index == self.focus,
                disabled: matches!(item, MenuItem::Disabled(_)),
                ..State::default()
            };

            let (label, right) = match item {
                MenuItem::Label(label) => {
                    brush.label_left(
                        label,
                        crate::text::Style::new(13, 500),
                        row.inset(6),
                        brush.theme.text3,
                    );
                    continue;
                }
                MenuItem::Row(label) | MenuItem::Disabled(label) => (label, row.right()),
                MenuItem::Toggle(label, on) => {
                    let toggle = Toggle::new(row, on);
                    toggle.paint(brush, state);
                    (label, toggle.track().x)
                }
                MenuItem::Slider(label, percent) => {
                    let track = Self::track(row);
                    Slider::new(track, percent)
                        .knob(10)
                        .focused(state.focus)
                        .paint(brush);
                    (label, track.x)
                }
            };

            Row::new(Rect::from_edges(row.x, row.y, right, row.bottom()), label)
                .paint(brush, state);
        }
    }
}
