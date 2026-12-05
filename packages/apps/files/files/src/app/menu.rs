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
    window::{Role, Window},
};

#[derive(Clone, Copy)]
pub(super) enum MenuKind {
    More,
    Context,
    Shortcuts,
}

pub(super) enum Command {
    NewWindow,
    Hidden(bool),
    Shortcuts,
    Terminal(Option<PathBuf>),
    Open(PathBuf),
}

pub(super) struct PopupMenu {
    pub area: Rect,
    kind: MenuKind,
    model: Menu,
    target: Option<PathBuf>,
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
            MenuKind::Context if target.is_some() => 76,
            MenuKind::Context => 44,
            MenuKind::Shortcuts => 204,
        };

        let size = Size::new(272, height);
        let window = &app.window;
        let mut builder = Popup::builder(window.role.xdg_surface(), size)
            .anchor_rect(at.0, at.1, Size::new(1, 1))
            .anchor(Anchor::BottomRight)
            .gravity(Gravity::BottomRight)
            .constraints(ConstraintAdjustment::FlipY | ConstraintAdjustment::SlideX);
        if let Some(seat) = app.seat.wl_seat()
            && app.seat.serial() != 0
        {
            builder = builder.grab(seat, app.seat.serial());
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
            role,
            damage,
            buffer: DamageSurface::new(Some(scale)),
            shapes: Shapes::default(),
            configured: false,
        }
    }

    fn items(kind: MenuKind, has_target: bool, hidden: bool) -> ([MenuItem<'static>; 6], usize) {
        let blank = MenuItem::Row("");
        let mut items = [blank; 6];

        let values: &[MenuItem<'static>] = match kind {
            MenuKind::More => &[
                MenuItem::Row("New window"),
                MenuItem::Toggle("Show hidden files", hidden),
                MenuItem::Row("Keyboard shortcuts"),
            ],
            MenuKind::Context if has_target => {
                &[MenuItem::Row("Open"), MenuItem::Row("Open in terminal")]
            }
            MenuKind::Context => &[MenuItem::Row("Open in terminal")],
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
        let (items, count) = Self::items(self.kind, self.target.is_some(), hidden);
        self.model.key(key, &items[..count])
    }

    pub fn click(&mut self, x: i32, y: i32, hidden: bool) -> MenuAction {
        let (items, count) = Self::items(self.kind, self.target.is_some(), hidden);
        self.model.click(self.area, &items[..count], x, y)
    }

    pub fn command(&self, action: MenuAction) -> Option<Command> {
        match (self.kind, action) {
            (MenuKind::More, MenuAction::Activate(0)) => Some(Command::NewWindow),
            (MenuKind::More, MenuAction::Toggle(1, hidden)) => Some(Command::Hidden(hidden)),
            (MenuKind::More, MenuAction::Activate(2)) => Some(Command::Shortcuts),
            (MenuKind::Context, MenuAction::Activate(0)) if let Some(target) = &self.target => {
                Some(Command::Open(target.clone()))
            }
            (MenuKind::Context, MenuAction::Activate(_)) => {
                Some(Command::Terminal(self.target.clone()))
            }
            _ => None,
        }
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
        let (items, count) = Self::items(self.kind, self.target.is_some(), settings.hidden);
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
            },
        )?;
        Ok(())
    }
}
