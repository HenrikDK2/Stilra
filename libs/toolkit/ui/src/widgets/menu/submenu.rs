//! Hover intent for submenu rows: a short delay before opening or closing, and a
//! tolerance for pointers aiming at an open submenu across the rows in between.

use super::{Driver, Menu, popup::PopupItem};
use crate::Rect;

/// Hover time before a submenu opens or closes.
///
/// Windows documents 400 ms (`MenuShowDelay`); GTK's historical default was 225 ms.
/// Qt and KDE expose the same delay as `SH_Menu_SubMenuPopupDelay` and keep a submenu
/// open while the pointer aims at it ("sloppy submenus"), as GTK does with its popdown
/// delay. 250 ms sits between them.
const DELAY_NS: u64 = 250_000_000;

/// What a submenu hover decided to do once its delay passed.
///
/// ```text
/// use stilra_ui::widgets::SubmenuIntent;
/// assert_ne!(SubmenuIntent::Open(1), SubmenuIntent::Close);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmenuIntent {
    /// Open the submenu of this row, replacing any other open submenu.
    Open(usize),
    /// Close the open submenu.
    Close,
}

/// The submenu currently open beside a menu.
///
/// ```text
/// use stilra_ui::{Rect, widgets::OpenSubmenu};
/// let open = OpenSubmenu { row: 2, area: Rect::new(200, 40, 160, 120) };
/// assert_eq!(open.row, 2);
/// ```
/// When a submenu hover event happened, and the test time scale dividing the delay.
///
/// ```text
/// use stilra_ui::widgets::HoverClock;
/// let clock = HoverClock { now: 1_000, time_scale: 1 };
/// assert_eq!(clock.time_scale, 1);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct HoverClock {
    /// Monotonic nanoseconds.
    pub now: u64,
    /// `WM_TEST_TIME_SCALE`; 1 outside tests.
    pub time_scale: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct OpenSubmenu {
    /// Row of the parent menu that opened it.
    pub row: usize,
    /// Its surface in the parent menu's coordinates.
    pub area: Rect,
}

/// Pending open or close of a submenu, with its due time.
#[derive(Default)]
pub(super) struct SubmenuHover {
    pending: Option<(SubmenuIntent, u64)>,
    last: Option<(i32, i32)>,
}

impl SubmenuHover {
    fn delay(time_scale: u32) -> u64 {
        DELAY_NS / u64::from(time_scale.max(1))
    }

    fn pointer(
        &mut self,
        clock: HoverClock,
        at: Option<(i32, i32)>,
        row: Option<(usize, bool)>,
        open: Option<OpenSubmenu>,
    ) {
        let previous = std::mem::replace(&mut self.last, at);
        let Some(at) = at else {
            self.pending = None;
            return;
        };

        let intent = match (row, open) {
            (Some((row, _)), Some(open)) if row == open.row => {
                self.pending = None;
                return;
            }
            (Some((row, true)), _) => SubmenuIntent::Open(row),
            (Some(_), Some(_)) => SubmenuIntent::Close,
            (Some(_), None) => {
                self.pending = None;
                return;
            }
            // Separators and padding keep whatever was decided before.
            (None, _) => return,
        };

        let aimed = open.is_some_and(|open| aimed(previous, at, open.area));

        if aimed || self.pending.is_none_or(|(pending, _)| pending != intent) {
            self.pending = Some((
                intent,
                clock.now.saturating_add(Self::delay(clock.time_scale)),
            ));
        }
    }
}

/// Whether moving from `previous` to `at` heads for the near edge of `target`: `at` lies
/// inside the triangle spanned by `previous` and that edge.
fn aimed(previous: Option<(i32, i32)>, at: (i32, i32), target: Rect) -> bool {
    let Some(from) = previous.filter(|&from| from != at) else {
        return false;
    };

    let edge = if target.x >= from.0 {
        target.x
    } else {
        target.right()
    };
    let (top, bottom) = ((edge, target.y), (edge, target.bottom()));
    let side = |a: (i32, i32), b: (i32, i32)| {
        i64::from(b.0 - a.0) * i64::from(at.1 - a.1) - i64::from(b.1 - a.1) * i64::from(at.0 - a.0)
    };

    let signs = [side(from, top), side(top, bottom), side(bottom, from)];

    signs.iter().all(|&sign| sign >= 0) || signs.iter().all(|&sign| sign <= 0)
}

impl Menu {
    /// Track the pointer over a popup menu for submenu hover. Call it after
    /// [`Menu::hover_popup`] with the same position and rows, and the open submenu if
    /// any. `None` for `at` means
    /// the pointer left the menu.
    ///
    /// ```text
    /// use stilra_ui::{Rect, widgets::{HoverClock, Menu, PopupItem, SubmenuIntent}};
    /// let items = [PopupItem::new("Open With").submenu(), PopupItem::new("Copy")];
    /// let area = Rect::new(0, 0, 200, 100);
    /// let mut menu = Menu::popup();
    /// let at = Some((60, 24));
    /// menu.hover_popup(area, at, 2, |index| items[index]);
    /// let clock = HoverClock { now: 0, time_scale: 1 };
    /// menu.submenu_hover(clock, at, 2, |index| items[index], None);
    /// assert_eq!(menu.submenu_due(u64::MAX), Some(SubmenuIntent::Open(0)));
    /// ```
    pub fn submenu_hover<'a>(
        &mut self,
        clock: HoverClock,
        at: Option<(i32, i32)>,
        count: usize,
        items: impl Fn(usize) -> PopupItem<'a>,
        open: Option<OpenSubmenu>,
    ) {
        let row = self
            .hover
            .filter(|&index| index < count)
            .map(|index| (index, items(index).is_submenu()));

        self.submenu.pointer(clock, at, row, open);
    }

    /// The hover decision once its delay passed. It stays pending until then.
    pub fn submenu_due(&mut self, now: u64) -> Option<SubmenuIntent> {
        let (intent, due) = self.submenu.pending?;

        (due <= now).then(|| {
            self.submenu.pending = None;
            intent
        })
    }

    /// Monotonic nanosecond time at which [`Menu::submenu_due`] has a decision.
    pub fn submenu_deadline(&self) -> Option<u64> {
        self.submenu.pending.map(|(_, due)| due)
    }

    /// Drop the pending decision, for example when the pointer entered the submenu.
    pub fn submenu_cancel(&mut self) {
        self.submenu.pending = None;
    }

    /// Whether the last key moved the focus, so the focus row is showing.
    pub fn keyed(&self) -> bool {
        self.driver == Driver::Keys
    }

    /// Show the focus on the first enabled row, as after the keyboard opened this menu.
    ///
    /// ```text
    /// use stilra_ui::widgets::{Menu, PopupItem};
    /// let items = [PopupItem::separator(), PopupItem::new("Copy")];
    /// let mut menu = Menu::popup().quiet_focus();
    /// menu.focus_first(2, |index| items[index]);
    /// assert!(menu.keyed());
    /// ```
    pub fn focus_first<'a>(&mut self, count: usize, items: impl Fn(usize) -> PopupItem<'a>) {
        self.focus = (0..count)
            .find(|&index| items(index).is_enabled_row())
            .unwrap_or(0);
        self.hover = None;
        self.driver = Driver::Keys;
    }
}
