mod paint;

use std::path::PathBuf;

use files_core::Column;
use stilra_app::{
    DamageSurface, Size,
    ui::{
        Damage, Rect, Shapes,
        widgets::{Menu, MenuAction, MenuItem},
    },
    wl::{
        Popup, SurfaceScale,
        xdg::{Anchor, ConstraintAdjustment, Gravity},
    },
};

use super::{App, bindings::Action, window::Role};

#[derive(Clone, Copy)]
pub(super) enum MenuKind {
    More,
    Context,
    Archive(bool, u32),
    Folder,
    Place,
    Bookmark(bool, Option<u32>),
    Shortcuts,
    GridMore,
    Sort,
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
    Bookmark(super::sidebar::bookmarks::MenuAction, PathBuf),
}

pub(super) struct PopupMenu {
    pub area: Rect,
    kind: MenuKind,
    model: Menu,
    target: Option<PathBuf>,
    paste: bool,
    compress: Option<MenuItem<'static>>,
    archiver_hint: bool,
    pub role: Popup,
    buffer: DamageSurface,
    shapes: Shapes,
    pub configured: bool,
    pub damage: Damage,
}

impl PopupMenu {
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

        let height = paint::height(kind, target.is_some(), compress);
        let size = Size::new(272, height);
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

        if let Some(seat) = app.seat.wl_seat()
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
            paste: app.can_paste(),
            compress,
            archiver_hint: false,
            role,
            damage,
            buffer: DamageSurface::new(Some(scale)),
            shapes: Shapes::default(),
            configured: false,
        }
    }

    fn items(&self, hidden: bool) -> ([MenuItem<'static>; 9], usize) {
        let blank = MenuItem::Row("");
        let mut items = [blank; 9];
        let paste = MenuItem::Row;

        let extract = if matches!(self.kind, MenuKind::Archive(true, _)) {
            MenuItem::Row
        } else {
            MenuItem::Disabled
        };

        let values: &[MenuItem<'static>] = match self.kind {
            MenuKind::Archive(..) => &[
                extract("Extract here"),
                extract("Extract to folder…"),
                MenuItem::Row("Cut"),
                MenuItem::Row("Copy"),
                MenuItem::Row("Rename"),
                MenuItem::Row("Move to Trash"),
            ],
            MenuKind::GridMore => &[
                MenuItem::Row("New window"),
                MenuItem::Toggle("Show hidden files", hidden),
                MenuItem::Row("Keyboard shortcuts"),
                MenuItem::Row("Sort by ▸"),
            ],
            MenuKind::Sort => &[
                MenuItem::Row("Name"),
                MenuItem::Row("Size"),
                MenuItem::Row("Modified"),
                MenuItem::Row("Type"),
            ],
            MenuKind::More => &[
                MenuItem::Row("New window"),
                MenuItem::Toggle("Show hidden files", hidden),
                MenuItem::Row("Keyboard shortcuts"),
            ],
            MenuKind::Context if self.target.is_some() => &[
                MenuItem::Row("Open"),
                MenuItem::Row("Cut"),
                MenuItem::Row("Copy"),
                MenuItem::Row("Rename"),
                MenuItem::Row("Move to Trash"),
            ],
            MenuKind::Context => &[
                MenuItem::Row("New folder"),
                paste("Paste"),
                MenuItem::Row("Open in terminal"),
                MenuItem::Row("Bookmark this folder"),
            ],
            MenuKind::Folder => &[
                MenuItem::Row("Open"),
                MenuItem::Row("Open in terminal"),
                MenuItem::Row("Cut"),
                MenuItem::Row("Copy"),
                paste("Paste into"),
                MenuItem::Row("Rename"),
                MenuItem::Row("Move to Trash"),
                MenuItem::Row("Bookmark"),
            ],
            MenuKind::Place => &[MenuItem::Row("Open"), MenuItem::Row("Open in terminal")],
            MenuKind::Bookmark(available, _) => super::sidebar::bookmarks::menu_items(available),
            MenuKind::Shortcuts => &[
                MenuItem::Row("Edit path     Ctrl+L"),
                MenuItem::Row("Filter     Ctrl+F"),
                MenuItem::Row("Back     Alt+Left"),
                MenuItem::Row("Parent     Alt+Up"),
                MenuItem::Row("Open in terminal     Ctrl+Alt+T"),
                MenuItem::Row("Reload     F5"),
            ],
        };

        items[..values.len()].copy_from_slice(values);
        let count = values.len();

        if let Some(item) = self.compress {
            items[count] = item;
            return (items, count + 1);
        }

        (items, count)
    }

    pub fn key(&mut self, key: u32, hidden: bool) -> MenuAction {
        let (items, count) = self.items(hidden);
        self.model.key(key, &items[..count])
    }

    pub fn click(&mut self, x: i32, y: i32, hidden: bool) -> MenuAction {
        let (items, count) = self.items(hidden);
        self.model.click(self.area, &items[..count], x, y)
    }

    pub fn command(&self, action: MenuAction) -> Option<Command> {
        use super::sidebar::bookmarks::{MenuAction as Bookmark, menu_command};

        match (self.kind, action) {
            (MenuKind::Context, MenuAction::Activate(5))
            | (MenuKind::Folder, MenuAction::Activate(8))
            | (MenuKind::Archive(..), MenuAction::Activate(6))
                if matches!(self.compress, Some(MenuItem::Row(_))) =>
            {
                self.target.clone().map(Command::Compress)
            }

            (MenuKind::Archive(true, _), MenuAction::Activate(index @ (0 | 1))) => self
                .target
                .clone()
                .map(|path| Command::Extract(path, index == 1)),
            (MenuKind::Archive(..), MenuAction::Activate(index @ 2..=5)) => {
                Some(Command::Operation(
                    [Action::Cut, Action::Copy, Action::Rename, Action::Trash][index - 2],
                ))
            }
            (MenuKind::Bookmark(available, _), MenuAction::Activate(index)) => {
                menu_command(available, index, self.target.clone()?)
            }
            (MenuKind::Folder, MenuAction::Activate(7)) => {
                Some(Command::Bookmark(Bookmark::Add, self.target.clone()?))
            }
            (MenuKind::Context, MenuAction::Activate(3)) if self.target.is_none() => {
                Some(Command::Operation(Action::Bookmark))
            }
            (MenuKind::More | MenuKind::GridMore, MenuAction::Activate(0)) => {
                Some(Command::NewWindow)
            }
            (MenuKind::More | MenuKind::GridMore, MenuAction::Toggle(1, hidden)) => {
                Some(Command::Hidden(hidden))
            }
            (MenuKind::More | MenuKind::GridMore, MenuAction::Activate(2)) => {
                Some(Command::Shortcuts)
            }
            (MenuKind::GridMore, MenuAction::Activate(3)) => Some(Command::SortMenu),
            (MenuKind::Sort, MenuAction::Activate(index)) => {
                [Column::Name, Column::Size, Column::Modified, Column::Type]
                    .get(index)
                    .copied()
                    .map(Command::Sort)
            }
            (MenuKind::Context | MenuKind::Folder | MenuKind::Place, MenuAction::Activate(0))
                if let Some(target) = &self.target =>
            {
                Some(Command::Open(target.clone()))
            }

            (MenuKind::Context, MenuAction::Activate(index)) => {
                let action = if self.target.is_some() {
                    [
                        Action::Open,
                        Action::Cut,
                        Action::Copy,
                        Action::Rename,
                        Action::Trash,
                    ]
                    .get(index)
                    .copied()
                } else {
                    [Action::NewFolder, Action::Paste].get(index).copied()
                };

                match action {
                    Some(Action::Paste) if !self.paste => None,
                    _ => Some(action.map_or(Command::Terminal(None), Command::Operation)),
                }
            }
            (MenuKind::Folder, MenuAction::Activate(4)) if self.paste => {
                self.target.clone().map(Command::PasteInto)
            }
            (MenuKind::Folder, MenuAction::Activate(index @ (2 | 3 | 5 | 6))) => {
                let action = match index {
                    2 => Action::Cut,
                    3 => Action::Copy,
                    5 => Action::Rename,
                    _ => Action::Trash,
                };

                Some(Command::Operation(action))
            }
            (MenuKind::Place | MenuKind::Folder, MenuAction::Activate(1)) => {
                Some(Command::Terminal(self.target.clone()))
            }
            _ => None,
        }
    }
}
