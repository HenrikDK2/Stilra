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
    wl::{
        KeyEvent, Popup, SurfaceScale,
        xdg::{Anchor, ConstraintAdjustment, Gravity},
    },
};

use super::{App, bindings::Action, open_with::OpenWith, window::Role};

#[derive(Clone, Copy)]
pub(super) enum MenuKind {
    More,
    Context,
    Archive(bool, u32),
    Folder,
    Place,
    Device,
    Bookmark(bool, Option<u32>),
    Shortcuts,
    GridMore,
    Sort,
    OpenWith,
    Properties,
}

pub(super) enum Command {
    NewWindow,
    Hidden(bool),
    Shortcuts,
    SortMenu,
    Sort(Column),
    Terminal(Option<PathBuf>),
    Open(PathBuf),
    Operation(Action),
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
    pub properties: Vec<String>,
    pub property_lease: Option<files_ops::properties::PropertyLease>,
    paste: bool,
    compress: Option<MenuItem<'static>>,
    flash_row: Option<usize>,
    archiver_hint: bool,
    pub role: Popup,
    buffer: DamageSurface,
    shapes: Shapes,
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
                MenuKind::Context | MenuKind::Folder | MenuKind::Archive(..)
            ))
        .then(|| {
            if app.archiver_available() {
                MenuItem::Row("Compress…")
            } else {
                MenuItem::Disabled("Compress…")
            }
        });

        let flash_row = (matches!(kind, MenuKind::Context | MenuKind::Archive(..))
            && target
                .as_deref()
                .is_some_and(stilra_udisks::flash::supported))
        .then_some(7 + usize::from(compress.is_some()));
        let height = paint::height(kind, target.is_some(), compress, flash_row.is_some());

        let width = if matches!(kind, MenuKind::Properties) {
            440
        } else {
            272
        };
        let size = Size::new(width, height);
        let window = &app.window;
        let mut builder = Popup::builder(window.role.xdg_surface(), size)
            .anchor_rect(at.0, at.1, Size::new(1, 1))
            .anchor(Anchor::BottomRight)
            .gravity(Gravity::BottomRight)
            .constraints(ConstraintAdjustment::FlipY | ConstraintAdjustment::SlideX);
        let serial = match kind {
            MenuKind::Archive(_, press) => press,
            MenuKind::Bookmark(_, Some(press)) => press,
            _ => app.seat.serial(),
        };

        // Details can open from the keyboard or after a loader reply, with no pointer press.
        if !matches!(kind, MenuKind::OpenWith | MenuKind::Properties)
            && let Some(seat) = app.seat.wl_seat()
            && serial != 0
        {
            builder = builder.grab(seat, serial);
        }

        let role = builder.build(
            &window.compositor,
            &window.wm_base,
            &window.queue,
            Role::Menu,
        );
        let scale = SurfaceScale::new(&window.scaling, role.surface(), &window.queue, Role::Menu);
        let area = Rect::new(0, 0, size.width as i32, size.height as i32);
        let mut damage = Damage::default();
        damage.add(area);

        Self {
            area,
            kind,
            model: Menu::default(),
            target,
            token: Self::next_token(),
            open_with: OpenWith::default(),
            properties: Vec::new(),
            property_lease: None,
            paste: app.can_paste(),
            compress,
            flash_row,
            archiver_hint: false,
            role,
            damage,
            buffer: DamageSurface::new(Some(scale)),
            shapes: Shapes::default(),
            configured: false,
        }
    }

    pub fn key(&mut self, event: KeyEvent, hidden: bool) -> MenuAction {
        match self.kind {
            MenuKind::OpenWith => {
                if self.open_with.edit(event) {
                    self.model = Menu::default();
                    return MenuAction::Redraw;
                }

                return self.model.key(event.key, &self.open_with.items());
            }
            MenuKind::Properties => {
                return self
                    .model
                    .key(event.key, &super::properties::items(&self.properties));
            }
            _ => {}
        }

        let (items, count) = self.items(hidden);

        self.model.key(event.key, &items[..count])
    }

    pub fn click(&mut self, x: i32, y: i32, hidden: bool) -> MenuAction {
        if matches!(self.kind, MenuKind::OpenWith) {
            return self.model.click(self.area, &self.open_with.items(), x, y);
        }

        if matches!(self.kind, MenuKind::Properties) {
            return MenuAction::Keep;
        }

        let (items, count) = self.items(hidden);

        self.model.click(self.area, &items[..count], x, y)
    }
}
