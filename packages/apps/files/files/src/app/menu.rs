mod commands;

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use files_core::Column;
use stilra_app::{
    DamageSurface, Size,
    ui::{
        Brush, Damage, Painter, Rect, Shapes,
        widgets::{Menu, MenuAction},
    },
    wl::{
        Error, KeyEvent, Popup, SurfaceScale,
        xdg::{Anchor, ConstraintAdjustment, Gravity},
    },
};

use super::{
    App,
    bindings::Action,
    open_with::OpenWith,
    window::{Role, Window},
};

#[derive(Clone, Copy)]
pub(super) enum MenuKind {
    More,
    Context,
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
        let height = match kind {
            MenuKind::More => 108,
            MenuKind::GridMore | MenuKind::Sort => 136,
            MenuKind::Context if target.is_some() => 230,
            MenuKind::Context => 136,
            MenuKind::Folder => 288,
            MenuKind::Place => 76,
            MenuKind::Device => 108,
            MenuKind::Bookmark(available, _) => {
                if available {
                    136
                } else {
                    76
                }
            }
            MenuKind::Shortcuts => 204,
            MenuKind::OpenWith | MenuKind::Properties => 320,
        };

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
        let open_with = &self.open_with;
        let properties = &self.properties;
        let kind = self.kind;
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
                brush.painter.fill(area, 14, brush.theme.popover);

                match kind {
                    MenuKind::OpenWith => model.paint(&mut brush, area, &open_with.items()),
                    MenuKind::Properties => {
                        model.paint(&mut brush, area, &super::properties::items(properties))
                    }
                    _ => model.paint(&mut brush, area, &items[..count]),
                }
            },
        )?;
        Ok(())
    }
}
