//! Parent and child menu pages: layout, hover, submenu intent and painting in one place.

use super::{
    Driver, HoverClock, Menu, MenuAction, OpenSubmenu, PopupItem, ROW_HEIGHT, SubmenuIntent,
};

#[cfg(feature = "icons")]
use crate::icon::Icons;
use crate::{
    Rect, Scale, Text,
    interact::{PointerFeedback, PointerHit},
    widgets::Brush,
};

/// Rows of every page of a stack, by page index (0 is the root, the last is shown on top).
pub trait MenuRows {
    fn count(&self, page: usize) -> usize;
    fn item(&self, page: usize, row: usize) -> PopupItem<'_>;
}

/// One page: its menu state, pointer tint and place in the shared surface.
#[derive(Default)]
pub struct MenuPage {
    pub view: Menu,
    pub feedback: PointerFeedback<usize>,
    pub bounds: Rect,
    /// Row of this page that opened the next one.
    pub anchor: usize,
}

/// Pages side by side, each opened from a row of the previous one.
/// The default stack starts with one [popup](Menu::popup) as its root.
///
/// ```
/// use stilra_ui::widgets::{Menu, MenuStack};
/// let mut stack = MenuStack::new(Menu::popup());
/// stack.open(2, Menu::popup());
/// assert_eq!(stack.parents(), 1);
/// ```
pub struct MenuStack {
    pages: Vec<MenuPage>,
    /// Parent page under the pointer; `None` when it is over the top page.
    over: Option<usize>,
    position: Option<(i32, i32)>,
    /// Row whose page was asked for and has not arrived.
    pub opening: Option<usize>,
    measured: Option<(u64, (i32, i32))>,
}

impl Default for MenuStack {
    fn default() -> Self {
        Self::new(Menu::popup())
    }
}

impl MenuStack {
    pub fn new(view: Menu) -> Self {
        Self {
            pages: vec![MenuPage {
                view,
                ..MenuPage::default()
            }],
            over: None,
            position: None,
            opening: None,
            measured: None,
        }
    }

    /// Place the top page, for a host that sizes its surface itself.
    pub fn bounded(mut self, bounds: Rect) -> Self {
        self.top_mut().bounds = bounds;
        self
    }

    /// Pages before the top one.
    pub fn parents(&self) -> usize {
        self.pages.len().saturating_sub(1)
    }

    pub fn page(&self, index: usize) -> &MenuPage {
        &self.pages[index]
    }

    pub fn top(&self) -> &MenuPage {
        &self.pages[self.parents()]
    }

    pub fn top_mut(&mut self) -> &mut MenuPage {
        let last = self.parents();
        &mut self.pages[last]
    }

    pub fn view(&mut self) -> &mut Menu {
        &mut self.top_mut().view
    }

    /// Index of the page that takes pointer input.
    pub fn active(&self) -> usize {
        self.over.unwrap_or_else(|| self.parents())
    }

    /// The parent page under the pointer; `None` over the top page.
    pub fn over(&self) -> Option<usize> {
        self.over
    }

    /// Treat the pointer as over parent page `page`, or the top page for `None`.
    pub fn hover_page(&mut self, page: Option<usize>) {
        self.over = page;
    }

    pub fn feedbacks(&self) -> impl Iterator<Item = &PointerFeedback<usize>> {
        self.pages.iter().map(|page| &page.feedback)
    }

    /// Swap the top page's menu for a fresh one; the layout is measured again.
    pub fn replace(&mut self, view: Menu) {
        let page = self.top_mut();
        page.view = view;
        page.feedback = PointerFeedback::default();
        self.measured = None;
    }

    /// Make the top page a parent, opened from its row `anchor`, and put `view` beside it.
    pub fn open(&mut self, anchor: usize, view: Menu) {
        self.top_mut().anchor = anchor;
        self.pages.push(MenuPage {
            view,
            ..MenuPage::default()
        });
        self.measured = None;
    }

    /// Keep `parents` parent pages and the top page only.
    pub fn truncate_parents(&mut self, parents: usize) {
        if parents < self.parents() {
            let top = self.pages.pop().unwrap_or_default();
            self.pages.truncate(parents);
            self.pages.push(top);
        }

        self.over = None;
        self.measured = None;
    }

    /// Whether row `row` of the page under the pointer has its page open or coming.
    pub fn shows(&self, row: usize) -> bool {
        match self.over {
            Some(index) => index + 1 == self.parents() && self.pages[index].anchor == row,
            None => self.opening == Some(row),
        }
    }

    /// Make the parent page under the pointer the top page; returns its index.
    pub fn close_over(&mut self) -> Option<usize> {
        let index = self.over.take()?;
        self.pages.truncate(index + 1);
        self.measured = None;

        Some(index)
    }

    /// Hover the pages under `position` and tint the rows; returns whether anything changed.
    pub fn hover(&mut self, position: Option<(i32, i32)>, rows: &impl MenuRows, now: u64) -> bool {
        let parents = self.parents();
        self.position = position;
        self.over = position.and_then(|(x, y)| {
            self.pages[..parents]
                .iter()
                .position(|page| page.bounds.contains(x, y))
        });
        let mut changed = false;

        for (index, page) in self.pages.iter_mut().enumerate() {
            changed |= page
                .view
                .hover_popup(page.bounds, position, rows.count(index), |row| {
                    rows.item(index, row)
                });
            changed |= page.feedback.track(page.view.hovered_action(), now);
        }

        changed
    }

    /// The row under the pointer on the active page.
    pub fn hit(&self) -> Option<usize> {
        self.pages[self.active()].view.hovered_action()
    }

    /// A press or release on the active page; returns whether tint changed and the row to run.
    pub fn button(&mut self, pressed: bool, now: u64) -> (bool, Option<usize>) {
        let hit = self.hit().map_or(PointerHit::None, PointerHit::Action);
        let active = self.active();

        self.pages[active].feedback.button(hit, pressed, now)
    }

    /// The keyboard takes over: the pointer tint goes and the top page has the focus.
    pub fn keyboard(&mut self) {
        self.over = None;
        self.position = None;

        for page in &mut self.pages {
            page.feedback = PointerFeedback::default();
            page.view.submenu_cancel();
        }
    }

    /// Scroll only the page under the pointer. Row mappings change on a scroll,
    /// so a press or pending submenu must not transfer to the new row.
    pub fn scroll_at(
        &mut self,
        at: (i32, i32),
        rows: &impl MenuRows,
        now: u64,
        apply: impl FnOnce(&mut crate::scroll::Scroller),
    ) -> bool {
        let Some(index) = self
            .pages
            .iter()
            .position(|page| page.bounds.contains(at.0, at.1))
        else {
            return false;
        };
        let page = &mut self.pages[index];
        if !page.view.scroll_popup(
            page.bounds,
            rows.count(index),
            |row| rows.item(index, row),
            apply,
        ) {
            return false;
        }
        for page in &mut self.pages {
            page.feedback.take_press();
            page.view.submenu_cancel();
        }
        self.hover(Some(at), rows, now);
        true
    }

    /// A key on the top page.
    pub fn key(&mut self, code: u32, rows: &impl MenuRows) -> MenuAction {
        self.keyboard();
        let index = self.parents();
        let page = &mut self.pages[index];

        page.view
            .key_popup(page.bounds, code, rows.count(index), |row| {
                rows.item(index, row)
            })
    }

    /// Feed the pointer to the submenu hover of each page.
    pub fn track_submenu(
        &mut self,
        clock: HoverClock,
        position: Option<(i32, i32)>,
        rows: &impl MenuRows,
    ) {
        let parents = self.parents();

        for index in 0..=parents {
            let open = (index < parents).then(|| OpenSubmenu {
                row: self.pages[index].anchor,
                area: self.pages[index + 1].bounds,
            });
            let at = position.filter(|_| self.active() == index);
            self.pages[index].view.submenu_hover(
                clock,
                at,
                rows.count(index),
                |row| rows.item(index, row),
                open,
            );
        }
    }

    /// A due hover decision with the parent page it came from (`None` for the top page).
    pub fn submenu_due(&mut self, now: u64) -> Option<(Option<usize>, SubmenuIntent)> {
        let parents = self.parents();

        self.pages.iter_mut().enumerate().find_map(|(index, page)| {
            Some((
                (index < parents).then_some(index),
                page.view.submenu_due(now)?,
            ))
        })
    }

    pub fn submenu_deadline(&self) -> Option<u64> {
        self.pages
            .iter()
            .filter_map(|page| page.view.submenu_deadline())
            .min()
    }

    /// Paint every page inside `body`, with the pointer tint sampled at `sample`.
    pub fn paint(
        &mut self,
        brush: &mut Brush,
        body: Rect,
        #[cfg(feature = "icons")] mut icons: Option<&mut Icons>,
        rows: &impl MenuRows,
        sample: u64,
    ) {
        for (index, page) in self.pages.iter_mut().enumerate() {
            page.view.pointer_feedback(page.feedback, sample);
            page.view.paint_popup(
                brush,
                page.bounds.intersection(body),
                #[cfg(feature = "icons")]
                icons.as_deref_mut(),
                #[cfg(not(feature = "icons"))]
                None,
                rows.count(index),
                |row| rows.item(index, row),
            );
        }
    }
}

impl Menu {
    /// Height of one popup row, in logical pixels.
    pub const POPUP_ROW_HEIGHT: i32 = ROW_HEIGHT;

    /// Paint every row with a sampled tint, `tints[row]`, for hosts that keep their own feedback.
    ///
    /// ```
    /// use stilra_ui::widgets::Menu;
    /// let mut menu = Menu::popup();
    /// menu.popup_tints([0.0, 0.5]);
    /// ```
    pub fn popup_tints(&mut self, tints: impl IntoIterator<Item = f32>) {
        self.tints = tints.into_iter().map(|tint| tint.clamp(0.0, 1.0)).collect();
    }

    /// Put the keyboard focus on row `index` and show it.
    pub fn set_focus(&mut self, index: usize) {
        self.focus = index;
        self.driver = Driver::Keys;
    }
}

mod measure;

#[cfg(test)]
mod tests;
