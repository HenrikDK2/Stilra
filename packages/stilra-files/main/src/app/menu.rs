pub(super) mod commands;
mod custom;
mod hints;
mod keys;
mod kinds;
mod layout;
mod paint;
pub(super) mod rows;
mod run;
mod submenu;
pub(super) use custom::Custom;
pub(in crate::app) use kinds::{Command, MenuKind};
pub(super) use layout::Layout;

use std::{path::PathBuf, sync::Arc};

use files_ops::apps::Choices;
use stilra_app::{
    DamageSurface, Size,
    ui::{
        Damage, Rect, Shapes,
        widgets::{Menu, MenuAction, MenuItem, MenuStack},
    },
    wl::{
        KeyEvent, Popup,
        xdg::{Anchor, ConstraintAdjustment, Gravity},
    },
};

use super::{App, open_with::OpenWith, window::Role};

pub(super) struct PopupMenu {
    pub child: Option<Box<Self>>,
    /// Row and top edge of the submenu that `child` shows.
    pub open: Option<(usize, i32)>,
    /// Whether keys go to `child`; a submenu opened by hover waits for the pointer.
    pub focus_child: bool,
    pub area: Rect,
    pub data: MenuData,
    /// One page: each submenu has a surface of its own.
    pub stack: MenuStack,
    motion: stilra_app::pointer::Motion,
    /// Wheel and touchpad state for a menu taller than its surface.
    scroll: paint::MenuScroll,
    pub token: u64,
    pub open_with: OpenWith,
    pub keyboard_focus: Option<Role>,
    pub role: Popup,
    buffer: DamageSurface,
    shapes: Shapes,
    frost_region: stilra_app::FrostRegion,
    pub configured: bool,
    pub position: Option<(i32, i32)>,
    pub damage: Damage,
}

pub(super) struct MenuData {
    pub kind: MenuKind,
    pub target: Option<PathBuf>,
    pub choices: Option<Arc<Choices>>,
    pub default_label: String,
    editor_label: String,
    paste: bool,
    removal: [MenuItem<'static>; 2],
    hints: hints::Hints,
    compress: Option<bool>,
    flash: bool,
    layout: Option<Vec<commands::Choice<'static>>>,
    actions: Vec<Custom>,
}

pub(super) struct PendingMenu {
    pub token: u64,
    pub generation: u64,
    pub kind: MenuKind,
    pub at: (i32, i32),
    /// Serial of the press that asked for the menu; the popup grab needs it after the lookup.
    pub serial: u32,
}

impl PopupMenu {
    pub fn new(
        app: &mut App,
        kind: MenuKind,
        at: (i32, i32),
        target: Option<PathBuf>,
        choices: Option<Arc<Choices>>,
    ) -> Self {
        Self::with_grab(app, kind, at, target, choices, true)
    }

    /// Build a menu; `grab` false maps a submenu without its own popup grab, so a
    /// hover-opened child leaves keyboard focus with the parent's grab.
    pub fn with_grab(
        app: &mut App,
        kind: MenuKind,
        at: (i32, i32),
        target: Option<PathBuf>,
        choices: Option<Arc<Choices>>,
        grab: bool,
    ) -> Self {
        let compress = compress_row(app, kind, target.is_some());

        let flash = matches!(kind, MenuKind::Context { .. } | MenuKind::Archive { .. })
            && target
                .as_deref()
                .is_some_and(stilra_udisks::flash::supported);
        let removal =
            MenuItem::file_removal(target.is_none() || !files_ops::places::in_trash(app.current()));
        let default_label = choices
            .as_ref()
            .and_then(|choices| choices.default.as_ref())
            .map_or_else(String::new, |entry| format!("Open with {}", entry.name));
        let editor_label = match choices.as_ref().map(|choices| choices.editors.as_slice()) {
            Some([editor]) => format!("Open in {}", editor.name),
            _ => "Open in editor".to_owned(),
        };

        let data = MenuData {
            kind,
            target,
            removal,
            hints: hints::Hints::new(&app.settings.bindings),
            compress,
            flash,
            layout: app.settings.menu.resolve(kind, &app.settings.actions),
            actions: app.settings.actions.clone(),
            choices,
            default_label,
            editor_label,
            paste: app.can_paste(),
        };

        let size = data.popup_size(app);
        let window = &app.window;

        let serial = match kind {
            MenuKind::Archive { press_serial, .. } | MenuKind::Context { press_serial, .. } => {
                press_serial
            }
            MenuKind::Bookmark {
                press_serial: Some(press),
                ..
            } => press,
            MenuKind::Applications | MenuKind::Editors | MenuKind::Sort => app.seat.press_serial(),
            _ => app.menu_serial.take().unwrap_or_else(|| app.seat.serial()),
        };

        // Details can open from the keyboard or after a loader reply, with no pointer press.
        let grab = app
            .seat
            .wl_seat()
            .filter(|_| grab && !matches!(kind, MenuKind::OpenWith));
        let popup = if let Some(parent) = app.menu.as_ref().filter(|_| {
            matches!(
                kind,
                MenuKind::Applications | MenuKind::Editors | MenuKind::Sort
            )
        }) {
            let builder = Popup::builder(parent.role.xdg_surface(), size)
                .anchor_rect(0, at.1, Size::new(parent.area.width as u32, 1))
                .anchor(Anchor::TopRight)
                .gravity(Gravity::BottomRight)
                .constraints(ConstraintAdjustment::FlipX | ConstraintAdjustment::SlideY);

            if let Some(seat) = grab {
                builder.grab(seat, serial)
            } else {
                builder
            }
        } else {
            window
                .shell
                .point_popup(&window.role, size, at, grab.map(|seat| (seat, serial)))
        };
        let token = super::next_token();
        let (role, scale) = window.shell.popup(popup, Role::Menu(token));
        let area = Rect::new(0, 0, size.width as i32, size.height as i32);
        let mut damage = Damage::default();
        damage.add(area);

        Self {
            child: None,
            open: None,
            focus_child: false,
            area,
            data,
            stack: MenuStack::new(if matches!(kind, MenuKind::OpenWith) {
                Menu::default().frosted()
            } else {
                Menu::popup().quiet_focus().frosted()
            })
            .bounded(area),
            motion: Default::default(),
            scroll: Default::default(),
            token,
            open_with: OpenWith::default(),
            keyboard_focus: app.seat.keyboard_focus(),
            role,
            damage,
            buffer: DamageSurface::new(Some(scale)),
            shapes: Shapes::default(),
            frost_region: Default::default(),
            configured: false,
            position: None,
        }
    }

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
}

impl MenuData {
    fn popup_size(&self, app: &mut App) -> Size {
        if matches!(self.kind, MenuKind::OpenWith) {
            let applications = self.choices.as_ref().map_or(0, |choices| choices.all.len());
            let rows = applications.clamp(1, 8) + 2;
            let height = Menu::default().content_height(rows) + 2 * Menu::POPUP_ROW_INSET;
            return Size::new(336, height as u32);
        }

        let declaration = self.declaration(app.settings.hidden);
        let rows = declaration.rows();
        let scale = app.window.target.scale();
        let (width, height) =
            Menu::popup_size(&mut app.text, scale, rows.len(), |index| rows.at(index).1);
        let leading = (0..rows.len()).any(|index| rows.at(index).1.icon.is_some());
        let floor = self.kind.popup_floor(&mut app.text, scale, leading);

        Size::new(
            self.kind.popup_width(width, floor, app.view_size.width),
            height.min(app.view_size.height.max(160) as i32) as u32,
        )
    }

    fn declaration(&self, hidden: bool) -> rows::Declaration<'_> {
        rows::Declaration {
            kind: self.kind,
            removal: self.removal,
            hints: &self.hints,
            compress: self.compress,
            flash: self.flash,
            layout: self.layout.as_deref(),
            actions: &self.actions,
            choices: self.choices.as_deref(),
            default_label: &self.default_label,
            editor_label: &self.editor_label,
            paste: self.paste,
            hidden,
        }
    }
}

/// Whether the menu offers Compress, and whether it is enabled. A lone archive is
/// already compressed; with others selected it joins the new archive.
fn compress_row(app: &App, kind: MenuKind, targeted: bool) -> Option<bool> {
    let archive_alone = matches!(kind, MenuKind::Archive { .. }) && app.selected_at_most_one();

    (targeted
        && !archive_alone
        && matches!(
            kind,
            MenuKind::Context { .. } | MenuKind::Folder { .. } | MenuKind::Archive { .. }
        ))
    .then(|| app.archiver_available())
}
