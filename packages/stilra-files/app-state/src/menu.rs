//! Popup menu surface, scroll, hit-testing, and painting state.

mod paint;

use files_menu::{MenuData, MenuKind, open_with::OpenWith};
use stilra_app::{
    DamageSurface,
    ui::{
        Damage, Rect, Shapes,
        widgets::{Menu, MenuAction, MenuStack},
    },
    wl::{KeyEvent, Popup},
};

use crate::window::Role;

/// Scroll input state and the motion preference as of the last paint.
#[derive(Default)]
pub struct MenuScroll {
    pub feed: stilra_app::ScrollFeed,
    pub animate: bool,
}

pub struct PopupMenu {
    pub child: Option<Box<Self>>,
    /// Row and top edge of the submenu that `child` shows.
    pub open: Option<(usize, i32)>,
    /// Whether keys go to `child`; a submenu opened by hover waits for the pointer.
    pub focus_child: bool,
    pub area: Rect,
    pub data: MenuData,
    /// One page: each submenu has a surface of its own.
    pub stack: MenuStack,
    pub motion: stilra_app::pointer::Motion,
    /// Wheel and touchpad state for a menu taller than its surface.
    pub scroll: MenuScroll,
    pub token: u64,
    pub open_with: OpenWith,
    pub keyboard_focus: Option<Role>,
    pub role: Popup,
    pub buffer: DamageSurface,
    pub shapes: Shapes,
    pub frost_region: stilra_app::FrostRegion,
    pub configured: bool,
    pub position: Option<(i32, i32)>,
    pub damage: Damage,
}

impl PopupMenu {
    pub fn key(&mut self, event: KeyEvent, hidden: bool) -> MenuAction {
        self.stack
            .view()
            .set_frame(stilra_sys::time::monotonic_ns(), self.scroll.animate);

        if matches!(self.data.kind, MenuKind::OpenWith) {
            if self.open_with.edit(event) {
                *self.stack.view() = Menu::default().frosted();
                return MenuAction::Redraw;
            }

            let items = self.open_with.items(self.keyboard_focus.is_some());

            return self.stack.view().key(event.key, &items);
        }

        let rows = self.data.declaration(hidden).rows();
        let area = self.area;

        self.stack
            .view()
            .key_popup(area, event.key, rows.len(), |index| rows.at(index).1)
    }

    pub fn click(&mut self, x: i32, y: i32, hidden: bool) -> MenuAction {
        if matches!(self.data.kind, MenuKind::OpenWith) {
            let (area, items) = (
                self.rows(),
                self.open_with.items(self.keyboard_focus.is_some()),
            );

            return self.stack.view().click(area, &items, x, y);
        }

        self.hover(Some((x, y)), hidden);

        self.stack
            .hit()
            .map_or(MenuAction::Keep, MenuAction::Activate)
    }

    /// Follow the Shift key while the menu is open: its removal row and hint swap live.
    pub fn follow_shift(&mut self, held: bool) {
        if self.data.kind.shift().is_some_and(|shift| shift != held) {
            self.data.kind = self.data.kind.with_shift(held);
            self.damage.add(self.area);
        }

        if let Some(child) = self.child.as_mut() {
            child.follow_shift(held);
        }
    }

    pub fn for_token(&mut self, token: u64) -> Option<&mut Self> {
        if token == self.token {
            Some(self)
        } else {
            self.child
                .as_deref_mut()
                .filter(|child| child.token == token)
        }
    }

    pub fn damage_menu(&mut self) {
        self.damage.add(self.area);

        if let Some(child) = self.child.as_mut() {
            child.damage_menu();
        }
    }

    pub fn submenu_top(&self, action: MenuAction, hidden: bool) -> i32 {
        let rows = self.data.declaration(hidden).rows();

        let index = match action {
            MenuAction::Activate(index) => index,
            _ => 0,
        };

        self.stack
            .top()
            .view
            .popup_row(self.area, index, |index| rows.at(index).1)
            .y
            - Menu::POPUP_ROW_INSET
    }

    /// The open submenu's surface beside this menu, in this menu's coordinates.
    pub fn open_submenu(&self) -> Option<stilra_app::ui::widgets::OpenSubmenu> {
        let (row, top) = self.open?;
        let child = self.child.as_ref()?;
        Some(stilra_app::ui::widgets::OpenSubmenu {
            row,
            area: child_area(child.position, (self.area.width, top), child.area),
        })
    }

    /// Show the focus on the submenu's first row after the keyboard opened it.
    pub fn reveal_child(&mut self, keyboard: bool, hidden: bool) {
        if let Some(child) = self.child.as_mut().filter(|_| keyboard) {
            let rows = child.data.declaration(hidden).rows();
            child
                .stack
                .view()
                .focus_first(rows.len(), |index| rows.at(index).1);
            child.damage.add(child.area);
        }
    }
}

fn child_area(position: Option<(i32, i32)>, fallback: (i32, i32), child: Rect) -> Rect {
    let (x, y) = position.unwrap_or(fallback);
    Rect::new(x, y, child.width, child.height)
}

#[test]
fn flipped_and_shifted_submenu_uses_configured_hit_area() {
    let child = Rect::new(0, 0, 110, 200);
    let fallback = (160, 46);
    assert_eq!(
        child_area(None, fallback, child),
        Rect::new(160, 46, 110, 200)
    );
    let actual = child_area(Some((-110, -26)), fallback, child);
    assert!(actual.contains(-5, -10));
    assert!(!actual.contains(170, 50));
}
