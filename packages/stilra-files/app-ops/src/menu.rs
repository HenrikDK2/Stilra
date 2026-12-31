pub mod keys;
pub mod kinds;
pub mod run;
pub mod submenu;

pub use files_app_state::menu::PopupMenu;
use files_app_state::{App, Host, next_token, window::Role};
pub use files_menu::{Command, Custom, MenuData, MenuKind, PendingMenu, commands, hints};

use std::{path::PathBuf, sync::Arc};

use files_menu::open_with::OpenWith;
use files_ops::apps::Choices;
use stilra_app::{
    DamageSurface, Size,
    ui::{
        Damage, Rect, Shapes,
        widgets::{Menu, MenuItem, MenuStack},
    },
    wl::{
        Popup,
        xdg::{Anchor, ConstraintAdjustment, Gravity},
    },
};

use crate::ops_ui::{extract::ExtractImpl, names::NamesImpl};

pub fn new_popup_menu<D: Host>(
    app: &mut App<D>,
    kind: MenuKind,
    at: (i32, i32),
    target: Option<PathBuf>,
    choices: Option<Arc<Choices>>,
) -> PopupMenu {
    new_popup_menu_with_grab(app, kind, at, target, choices, true)
}

/// Build a menu; `grab` false maps a submenu without its own popup grab, so a
/// hover-opened child leaves keyboard focus with the parent's grab.
pub fn new_popup_menu_with_grab<D: Host>(
    app: &mut App<D>,
    kind: MenuKind,
    at: (i32, i32),
    target: Option<PathBuf>,
    choices: Option<Arc<Choices>>,
    grab: bool,
) -> PopupMenu {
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

    let (scale, view_size) = (app.window.target.scale(), app.view_size);
    let size = data.popup_size(&mut app.text, scale, view_size, app.settings.hidden);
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

    let token = next_token();
    let (role, scale) = app.create_popup(popup, Role::Menu(token));
    let area = Rect::new(0, 0, size.width as i32, size.height as i32);
    let mut damage = Damage::default();
    damage.add(area);

    PopupMenu {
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

/// Whether the menu offers Compress, and whether it is enabled. A lone archive is
/// already compressed; with others selected it joins the new archive.
fn compress_row<D: Host>(app: &App<D>, kind: MenuKind, targeted: bool) -> Option<bool> {
    let archive_alone = matches!(kind, MenuKind::Archive { .. }) && app.selected_at_most_one();

    (targeted
        && !archive_alone
        && matches!(
            kind,
            MenuKind::Context { .. } | MenuKind::Folder { .. } | MenuKind::Archive { .. }
        ))
    .then(|| app.archiver_available())
}
