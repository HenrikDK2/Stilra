use crate::{App, Hit, LEVELS, level};
use stilra_app::{
    ui::{
        IconKind, Rect,
        widgets::{Menu as Popup, PopupItem},
    },
    wl::KeyMods,
};

const MENU_WIDTH: i32 = 232;
const LEVEL_WIDTH: i32 = 166;
const GAP: i32 = 8;
const MARGIN: i32 = 8;
pub(crate) const LEVEL_SPACE: i32 = LEVEL_WIDTH + GAP + MARGIN;

pub(crate) struct Menu {
    pub bounds: Rect,
    pub title: String,
    pub items: [Rect; 7],
    pub levels: Option<Rect>,
    pub choices: [Rect; 5],
    pub checked: Option<usize>,
}

impl Menu {
    pub fn actions(title: &str, single: bool, left: bool) -> [PopupItem<'_>; 8] {
        let priority = PopupItem::new("Set priority")
            .symbol(IconKind::ChevronUp)
            .section();
        [
            PopupItem::heading(title),
            PopupItem::new("Details")
                .symbol(IconKind::Properties)
                .shortcut("Enter")
                .section(),
            PopupItem::new("Copy details")
                .symbol(IconKind::Copy)
                .shortcut("Ctrl+C"),
            if left {
                priority.submenu_left()
            } else {
                priority.submenu()
            },
            PopupItem::new("Suspend").symbol(IconKind::Pause),
            PopupItem::new("Resume").symbol(IconKind::Play),
            PopupItem::new(if single {
                "End process…"
            } else {
                "End processes…"
            })
            .symbol(IconKind::DoNotDisturb)
            .shortcut("Del")
            .destructive()
            .section(),
            PopupItem::new("Force end…")
                .symbol(IconKind::Close)
                .destructive(),
        ]
    }

    pub fn priorities(&self) -> [PopupItem<'static>; 5] {
        std::array::from_fn(|row| {
            let index = LEVELS.len() - 1 - row;
            let item = PopupItem::new(LEVELS[index]);
            if self.checked == Some(index) {
                item.symbol(IconKind::Check)
            } else {
                item
            }
        })
    }
}

/// Keep placement and the pointer gap in visible coordinates. Popup surfaces
/// also reserve space for their shadows.
fn place(window: Rect, x: i32, y: i32, width: i32, rows: &[PopupItem<'_>]) -> Rect {
    let height = Popup::popup_height(rows) - 2 * Popup::POPUP_SHADOW;
    Popup::place_popup(window.inset(MARGIN), (x, y), (width, height))
}

impl App {
    pub fn open_menu(&mut self, index: usize, x: i32, y: i32) {
        if let crate::table::Kind::Group(summary) = &self.visible[index].kind {
            let count = summary.count;
            // Expose the actual targets, including the main process, before selection.
            if !self.expanded.contains(&self.row(index).key) {
                self.toggle_group(index);
            }
            self.select(index + 1, KeyMods::NONE);
            self.select(index + count, KeyMods::SHIFT);
        } else if !self.selected(index) {
            self.select(index, KeyMods::NONE);
        }
        let p = self.row(index);
        let checked = self
            .eligible()
            .map(|p| level(p.nice))
            .next()
            .filter(|&value| self.eligible().all(|p| level(p.nice) == value));
        let protected = self.targets().filter(|p| p.protected()).count();
        let title = match (self.count(), protected) {
            (1, 0) => p.display_name().to_owned(),
            (1, _) => format!("{} · Protected", p.display_name()),
            (n, 0) => format!("{n} selected"),
            (n, _) => format!("{n} selected · {protected} protected"),
        };
        let bounds = self.layout.bounds;
        let x = x.clamp(MARGIN, (bounds.width - MENU_WIDTH - MARGIN).max(MARGIN));
        // Reserve a complete side for the submenu before the parent opens.
        let x = if x < LEVEL_SPACE {
            x.min((bounds.width - MENU_WIDTH - LEVEL_SPACE).max(MARGIN))
        } else {
            x
        };
        let rows = Menu::actions(&title, false, false);
        let bounds = place(bounds, x, y, MENU_WIDTH, &rows);
        let surface = bounds.inset(-Popup::POPUP_SHADOW);
        let view = Popup::popup();
        let items = std::array::from_fn(|i| view.popup_row(surface, i + 1, |r| rows[r]));
        self.cursor = Some(self.row_key(index));
        self.opener = Hit::Row(index);
        self.menu = Some(Menu {
            bounds,
            title,
            items,
            levels: None,
            choices: Default::default(),
            checked,
        });
        self.focus = Hit::Item(0);
        self.hover = Hit::None;
        self.pressed = Hit::None;
    }

    pub fn levels(&mut self, keyboard: bool) {
        if !self.enabled(Hit::Item(2)) {
            return;
        }
        let Some(menu) = &mut self.menu else {
            return;
        };
        let window = self.layout.bounds;
        let x = if menu.bounds.right() + LEVEL_SPACE <= window.width {
            menu.bounds.right() + GAP
        } else {
            (menu.bounds.x - LEVEL_WIDTH - GAP).max(MARGIN)
        };
        let rows = menu.priorities();
        let y = menu.items[2].y - Popup::POPUP_ROW_INSET + Popup::POPUP_SHADOW;
        let bounds = place(window, x, y, LEVEL_WIDTH, &rows);
        menu.levels = Some(bounds);
        let view = Popup::popup();
        let surface = bounds.inset(-Popup::POPUP_SHADOW);
        menu.choices =
            std::array::from_fn(|i| view.popup_row(surface, rows.len() - 1 - i, |r| rows[r]));
        if keyboard {
            self.focus = Hit::Level(menu.checked.unwrap_or(4));
        }
    }
}
