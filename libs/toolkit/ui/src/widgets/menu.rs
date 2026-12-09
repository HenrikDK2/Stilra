use super::{Brush, Row, Slider, TextField, Toggle};
use crate::{
    IconKind, Rect, TextEdit, ViewportGrid,
    interact::{PointerFeedback, State},
    text::Style,
};

mod actions;
mod popup;
mod scroll;
mod submenu;
use actions::ActionRows;
pub use popup::{PopupIcon, PopupItem};
use submenu::SubmenuHover;
pub use submenu::{HoverClock, OpenSubmenu, SubmenuIntent};

type ContextRow<'a, 'b> = dyn FnMut(&mut Brush, Rect, PopupItem<'a>, f32) + 'b;

/// One menu control and its current value.
///
/// ```
/// use stilra_ui::widgets::MenuItem;
/// let [move_to_trash, delete_permanently] = MenuItem::file_removal(true);
/// ```
#[derive(Clone, Copy)]
pub enum MenuItem<'a> {
    Row(&'a str),
    Action(PopupItem<'a>),
    Submenu(&'a str),
    Label(&'a str),
    Disabled(&'a str),
    Toggle(&'a str, bool),
    Slider(&'a str, u8),
    Field(&'a TextEdit, &'a str, bool),
}

impl MenuItem<'static> {
    /// Adjacent file removal controls. Set `can_trash` to false inside Trash.
    pub fn file_removal(can_trash: bool) -> [Self; 2] {
        let move_to_trash = if can_trash { Self::Row } else { Self::Disabled };

        [
            move_to_trash("Move to Trash"),
            Self::Row("Delete permanently    Shift+Delete"),
        ]
    }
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
/// ```text
/// use stilra_ui::widgets::{Menu, MenuAction, MenuItem};
/// let mut menu = Menu::default();
/// let items = [MenuItem::Toggle("Microphone", false)];
/// assert_eq!(menu.key(28, &items), MenuAction::Toggle(0, true));
/// ```
#[derive(Default)]
pub struct Menu {
    focus: usize,
    /// Painted offset; the scroller publishes it, other writes become jumps.
    scroll: i32,
    scroller: crate::scroll::Scroller,
    /// Host frame clock and motion preference, see [`Menu::set_frame`].
    frame: Option<(u64, bool)>,
    hover: Option<usize>,
    popup_tint: Option<(usize, f32)>,
    pointer_feedback: Option<(PointerFeedback<usize>, u64)>,
    action_rows: ActionRows,
    popup: bool,
    quiet_focus: bool,
    keyed: bool,
    submenu: SubmenuHover,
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
    /// Use compact, left-aligned popup rows with pointer highlighting.
    ///
    /// ```text
    /// use stilra_ui::widgets::Menu;
    /// assert_eq!(Menu::popup().content_height(2), 60);
    /// ```
    pub fn popup() -> Self {
        Self {
            popup: true,
            ..Self::default()
        }
    }

    /// Show the keyboard focus row only after a key moved it.
    /// Pointer-opened popups start with no highlighted row.
    ///
    /// ```
    /// use stilra_ui::widgets::Menu;
    /// let _ = Menu::popup().quiet_focus();
    /// ```
    pub fn quiet_focus(mut self) -> Self {
        self.quiet_focus = true;
        self
    }

    fn item_height(&self) -> i32 {
        if self.popup { 30 } else { ROW_HEIGHT }
    }

    pub fn content_height(&self, count: usize) -> i32 {
        self.item_height()
            .saturating_mul(i32::try_from(count).unwrap_or(i32::MAX))
    }

    /// Update hover using the same scrolled area as painting and clicking.
    pub fn hover_item(&mut self, area: Rect, position: Option<(i32, i32)>) -> bool {
        let next = position.and_then(|(x, y)| self.item_at(area, x, y));
        std::mem::replace(&mut self.hover, next) != next
    }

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

        self.hover = None;
        MenuAction::Redraw
    }

    fn activate(&self, item: MenuItem) -> MenuAction {
        match item {
            MenuItem::Toggle(_, on) => MenuAction::Toggle(self.focus, !on),
            MenuItem::Action(action) if !action.enabled => MenuAction::Keep,
            MenuItem::Row(_) | MenuItem::Submenu(_) | MenuItem::Action(_) => {
                MenuAction::Activate(self.focus)
            }
            MenuItem::Slider(_, _)
            | MenuItem::Label(_)
            | MenuItem::Disabled(_)
            | MenuItem::Field(..) => MenuAction::Keep,
        }
    }

    fn track(row: Rect) -> Rect {
        row.place((row.width / 2).min(96), 4, 1., 0.5)
    }

    pub fn item_at(&self, area: Rect, x: i32, y: i32) -> Option<usize> {
        area.contains(x, y)
            .then(|| ((y - area.y + self.scroll) / self.item_height()) as usize)
    }

    pub fn pointer_feedback(&mut self, feedback: PointerFeedback<usize>, now: u64) {
        self.pointer_feedback = Some((feedback, now));
    }

    fn pointer_tint(&self, index: usize) -> Option<f32> {
        self.pointer_feedback
            .map(|(feedback, now)| feedback.amount(index, now))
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

    /// Paint visible rows directly from a model, with the same focus and scroll as slices.
    pub fn paint_indexed<'a>(
        &mut self,
        brush: &mut Brush,
        area: Rect,
        count: usize,
        item: impl Fn(usize) -> MenuItem<'a>,
    ) {
        self.paint_items(brush, area, count, item, None);
    }

    fn paint_items<'a>(
        &mut self,
        brush: &mut Brush,
        area: Rect,
        count: usize,
        item: impl Fn(usize) -> MenuItem<'a>,
        mut context: Option<&mut ContextRow<'a, '_>>,
    ) {
        let grid = ViewportGrid::in_rect(area).row_height(self.item_height());
        self.focus = self.focus.min(count.saturating_sub(1));
        self.sync_scroll(grid.max_scroll(count));
        let goal = self.scroll_goal();
        let target = grid
            .reveal(self.focus, goal)
            .clamp(0, grid.max_scroll(count));

        if target != goal {
            self.scroll_to(target);
        }

        let clip = brush.painter.clip();
        brush.painter.set_clip(clip.intersection(area));

        for index in grid.visible(count, self.scroll) {
            let row = grid.cell(index, self.scroll).intersection(area);
            let item = item(index);
            let state = State {
                focus: index == self.focus && self.hover.is_none(),
                hover: self.hover == Some(index),
                disabled: matches!(item, MenuItem::Disabled(_)),
                ..State::default()
            };

            let tint = self
                .pointer_tint(index)
                .unwrap_or(if state.hover { 1.0 } else { 0.0 });
            let (label, right) = match item {
                MenuItem::Action(action) => {
                    if let Some(draw) = &mut context {
                        draw(brush, row, action, if state.focus { 1.0 } else { tint });
                    } else {
                        Row::new(row, action.label).paint(brush, state);
                    }

                    continue;
                }
                MenuItem::Field(edit, placeholder, focused) => {
                    TextField::new(row.inset(1))
                        .placeholder(placeholder)
                        .paint(brush, edit, focused);
                    continue;
                }
                MenuItem::Label(label) => {
                    brush.label_left(
                        label,
                        crate::text::Style::new(13, 500),
                        row.inset(6),
                        brush.theme.text3,
                    );
                    continue;
                }
                MenuItem::Row(label) | MenuItem::Submenu(label) | MenuItem::Disabled(label) => {
                    (label, row.right())
                }
                MenuItem::Toggle(label, on) => {
                    if let Some(draw) = &mut context {
                        draw(brush, row, PopupItem::new(label), tint);
                        Toggle::new(row.inset(6), on).paint(brush, state);
                        popup::separator(brush, row, row.bottom() - 1);
                        continue;
                    }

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

            let label_area = Rect::from_edges(row.x, row.y, right, row.bottom());

            if self.popup {
                paint_popup_row(brush, label_area, label, (item, index == 0), state, tint);
            } else {
                Row::new(label_area, label).paint(brush, state);
            }
        }

        brush.painter.set_clip(clip);
    }
}

fn paint_popup_row(
    brush: &mut Brush,
    mut label_area: Rect,
    label: &str,
    (item, first): (MenuItem<'_>, bool),
    state: State,
    tint: f32,
) {
    let ink = if state.disabled {
        brush.theme.text3
    } else if tint > 0.0 || state.focus {
        // Keep controls visible over the selected row.
        brush.tint(
            label_area.inset(1),
            7,
            brush.theme.accent,
            if state.focus { 1.0 } else { tint },
        );
        brush.theme.ink
    } else {
        brush.theme.text1
    };

    if matches!(item, MenuItem::Submenu(_)) {
        let arrow = label_area.place(26, label_area.height, 1., 0.5);
        brush
            .painter
            .glyph(0, IconKind::ChevronRight, arrow, 16, ink);
        label_area.width -= arrow.width;
    }

    let style = Style::new(13, if first { 650 } else { 500 });
    brush.label_left(label, style, label_area.inset(8), ink);
}
