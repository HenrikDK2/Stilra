mod commands;
mod paint;

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use files_core::Column;
use stilra_app::{
    DamageSurface, Size,
    ui::{
        Damage, Rect, Shapes,
        widgets::{Menu, MenuAction, MenuItem},
    },
    wl::{KeyEvent, Popup},
};

use super::{App, bindings::Action, open_with::OpenWith, window::Role};

#[derive(Clone, Copy)]
pub(super) enum MenuKind {
    Empty(bool),
    Context(u32, bool),
    Archive(bool, u32),
    Folder,
    Place(bool),
    Device,
    Bookmark(bool, Option<u32>),
    Shortcuts,
    Sort,
    OpenWith,
}

pub(super) enum Command {
    NewWindow,
    Hidden(bool),
    Shortcuts,
    SortMenu,
    Sort(Column),
    Terminal(Option<PathBuf>),
    Open(PathBuf),
    Run(PathBuf),
    Operation(Action),
    EmptyTrash,
    PasteInto(PathBuf),
    Extract(PathBuf, bool),
    Compress(PathBuf),
    Flash(PathBuf),
    Bookmark(super::sidebar::bookmarks::MenuAction, PathBuf),
    OpenWith(PathBuf),
    Properties(PathBuf),
    DeviceProperties(PathBuf),
}

pub(super) struct PopupMenu {
    pub area: Rect,
    pub kind: MenuKind,
    pub model: Menu,
    pub target: Option<PathBuf>,
    pub token: u64,
    pub open_with: OpenWith,
    pub keyboard_focus: Option<Role>,
    paste: bool,
    removal: [MenuItem<'static>; 2],
    compress: Option<MenuItem<'static>>,
    flash_row: Option<usize>,
    archiver_hint: bool,
    pub role: Popup,
    buffer: DamageSurface,
    shapes: Shapes,
    frost_region: stilra_app::FrostRegion,
    pub configured: bool,
    pub damage: Damage,
}

impl PopupMenu {
    pub fn next_token() -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    pub fn new(app: &App, kind: MenuKind, at: (i32, i32), target: Option<PathBuf>) -> Self {
        let compress = (target.is_some()
            && matches!(
                kind,
                MenuKind::Context(..) | MenuKind::Folder | MenuKind::Archive(..)
            ))
        .then(|| {
            if app.archiver_available() {
                MenuItem::Row("Compress…")
            } else {
                MenuItem::Disabled("Compress…")
            }
        });

        let flash_row = (matches!(kind, MenuKind::Context(..) | MenuKind::Archive(..))
            && target
                .as_deref()
                .is_some_and(stilra_udisks::flash::supported))
        .then_some(8 + usize::from(compress.is_some()));
        let height = paint::height(kind, compress, flash_row.is_some());

        let card_width = 272;
        let size = Size::new(card_width + 2 * paint::SHADOW as u32, height);
        let window = &app.window;

        let serial = match kind {
            MenuKind::Archive(_, press) | MenuKind::Context(press, _) => press,
            MenuKind::Bookmark(_, Some(press)) => press,
            _ => app.seat.serial(),
        };

        // Details can open from the keyboard or after a loader reply, with no pointer press.
        let grab = app
            .seat
            .wl_seat()
            .filter(|_| !matches!(kind, MenuKind::OpenWith));
        let popup =
            window
                .shell
                .point_popup(&window.role, size, at, grab.map(|seat| (seat, serial)));
        let (role, scale) = window.shell.popup(popup, Role::Menu);
        let area = Rect::new(0, 0, size.width as i32, size.height as i32);
        let mut damage = Damage::default();
        damage.add(area);

        let removal =
            MenuItem::file_removal(target.is_none() || !files_ops::places::in_trash(app.current()));

        Self {
            area,
            kind,
            model: Menu::popup(),
            target,
            token: Self::next_token(),
            open_with: OpenWith::default(),
            keyboard_focus: app.seat.keyboard_focus(),
            paste: app.can_paste(),
            removal,
            compress,
            flash_row,
            archiver_hint: false,
            role,
            damage,
            buffer: DamageSurface::new(Some(scale)),
            shapes: Shapes::default(),
            frost_region: Default::default(),
            configured: false,
        }
    }

    pub fn key(&mut self, event: KeyEvent, hidden: bool) -> MenuAction {
        if matches!(self.kind, MenuKind::OpenWith) {
            if self.open_with.edit(event) {
                self.model = Menu::popup();
                return MenuAction::Redraw;
            }

            return self.model.key(
                event.key,
                &self.open_with.items(self.keyboard_focus.is_some()),
            );
        }

        let (items, count) = self.items(hidden);

        self.model.key(event.key, &items[..count])
    }

    pub fn click(&mut self, x: i32, y: i32, hidden: bool) -> MenuAction {
        if matches!(self.kind, MenuKind::OpenWith) {
            return self.model.click(
                self.rows(),
                &self.open_with.items(self.keyboard_focus.is_some()),
                x,
                y,
            );
        }

        let (items, count) = self.items(hidden);

        self.model.click(self.rows(), &items[..count], x, y)
    }
}
