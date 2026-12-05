use std::path::PathBuf;

use stilra_app::{
    DamageSurface, Size,
    ui::{
        Brush, Damage, Painter, Rect, Shapes,
        widgets::{Menu, MenuAction, MenuItem},
    },
    wl::{
        Error, Popup, SurfaceScale,
        xdg::{Anchor, ConstraintAdjustment, Gravity},
    },
};

use super::{
    App,
    bindings::Action,
    window::{Role, Window},
};

#[derive(Clone, Copy)]
pub(super) enum MenuKind {
    More,
    Context,
    Archive(bool, u32),
    Folder,
    Place,
    Bookmark(bool, Option<u32>),
    Shortcuts,
}

pub(super) enum Command {
    NewWindow,
    Hidden(bool),
    Shortcuts,
    Terminal(Option<PathBuf>),
    Open(PathBuf),
    Operation(Action),
    PasteInto(PathBuf),
    Extract(PathBuf, bool),
    Bookmark(super::sidebar::bookmarks::MenuAction, PathBuf),
}

pub(super) struct PopupMenu {
    pub area: Rect,
    kind: MenuKind,
    model: Menu,
    target: Option<PathBuf>,
    paste: bool,
    archiver_hint: bool,
    pub role: Popup,
    buffer: DamageSurface,
    shapes: Shapes,
    pub configured: bool,
    pub damage: Damage,
}

impl PopupMenu {
    pub fn new(app: &App, kind: MenuKind, at: (i32, i32), target: Option<PathBuf>) -> Self {
        let height = match kind {
            MenuKind::More => 108,
            MenuKind::Context if target.is_some() => 166,
            MenuKind::Context => 136,
            MenuKind::Archive(true, _) => 204,
            MenuKind::Archive(false, _) => 236,
            MenuKind::Folder => 256,
            MenuKind::Place => 76,
            MenuKind::Bookmark(available, _) => {
                if available {
                    136
                } else {
                    76
                }
            }
            MenuKind::Shortcuts => 204,
        };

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
            archiver_hint: false,
            role,
            damage,
            buffer: DamageSurface::new(Some(scale)),
            shapes: Shapes::default(),
            configured: false,
        }
    }

    fn items(&self, hidden: bool) -> ([MenuItem<'static>; 8], usize) {
        let blank = MenuItem::Row("");
        let mut items = [blank; 8];
        let paste = MenuItem::Row;

        let values: &[MenuItem<'static>] = match self.kind {
            MenuKind::Archive(enabled, _) => {
                let extract = if enabled {
                    MenuItem::Row
                } else {
                    MenuItem::Disabled
                };
                items[..6].copy_from_slice(&[
                    extract("Extract here"),
                    extract("Extract to folder…"),
                    MenuItem::Row("Cut"),
                    MenuItem::Row("Copy"),
                    MenuItem::Row("Rename"),
                    MenuItem::Row("Move to Trash"),
                ]);

                return (items, 6);
            }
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

        (items, values.len())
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
            (MenuKind::More, MenuAction::Activate(0)) => Some(Command::NewWindow),
            (MenuKind::More, MenuAction::Toggle(1, hidden)) => Some(Command::Hidden(hidden)),
            (MenuKind::More, MenuAction::Activate(2)) => Some(Command::Shortcuts),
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

    pub fn hover(&mut self, at: Option<(i32, i32)>) {
        if !matches!(self.kind, MenuKind::Archive(false, _)) {
            return;
        }

        let hint = at
            .and_then(|(x, y)| self.model.item_at(self.area, x, y))
            .is_some_and(|index| index < 2);

        if hint != self.archiver_hint {
            self.archiver_hint = hint;
            self.damage.add(self.hint_area());
        }
    }

    fn hint_area(&self) -> Rect {
        Rect::new(8, self.area.bottom() - 34, self.area.width - 16, 28)
    }

    pub fn paint(
        &mut self,
        window: &Window,
        text: &mut stilra_app::ui::Text,
        settings: &super::theme::Settings,
    ) -> Result<(), Error> {
        if !self.configured {
            return Ok(());
        }

        let area = self.area;
        let scale = self.buffer.scale();
        let size = Size::new(area.width as u32, area.height as u32);
        let (items, count) = self.items(settings.hidden);
        let hint = self.archiver_hint.then(|| self.hint_area());
        let model = &mut self.model;
        let shapes = &mut self.shapes;
        self.buffer.paint(
            (self.role.surface(), size),
            (&window.shm, &window.queue),
            &mut self.damage,
            |pixels, clip| {
                pixels.fill(0);
                let mut painter = Painter::in_region(pixels, clip, scale, shapes);
                let mut brush = Brush::new(&mut painter, text, &settings.look.theme);
                model.paint(&mut brush, area, &items[..count]);

                if let Some(hint) = hint {
                    super::ops_ui::paint_archiver_hint(&mut brush, hint);
                }
            },
        )?;
        Ok(())
    }
}
