use files_app_input::prelude::*;
use files_app_ops::prelude::*;
mod focus;

use stilra_app::{
    CroppedSurface, DamageSurface, DesktopShell, ScrollViewport, Size,
    ui::Shapes,
    wl::{
        self, Configure, Error, Globals, KeyEvent, KeyMods, PointerEvent, Scale, ScaleHandler,
        Seat, SeatHandler, XdgHandler,
        wayland_client::{
            QueueHandle, delegate_noop,
            protocol::{
                wl_subcompositor::WlSubcompositor, wl_subsurface::WlSubsurface,
                wl_surface::WlSurface,
            },
        },
    },
};

use super::{App, ops_ui::Layer};
use wl::cursor_shapes::{
    wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
    wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};

pub(super) use files_app_state::window::{DEFAULT_SIZE, FirstFrame, Role, Visibility};
pub(super) type Window = files_app_state::window::Window<App>;

pub(super) fn new_window(globals: &Globals, queue: QueueHandle<App>) -> Result<Window, Error> {
    let activation = wl::activation::Activation::bind(globals, &queue);
    let cursor_shapes = globals.try_bind(&queue, 1);
    let shell = DesktopShell::bind(globals, queue)?;
    let builder = wl::Window::builder()
        .app_id("files")
        .title("Files")
        .min_size(Size::new(640, 420));
    let (role, scale) = shell.window(builder, Role::Main);
    let mode = stilra_sys::test_var!("WM_FILES_SCROLL");
    let viewport = mode
        .as_ref()
        .is_none_or(|mode| mode == "viewport")
        .then(|| {
            // paint_list_viewport fills both children with solid_window_color.
            Some(ScrollViewport::new_opaque(
                CroppedSurface::new(globals, &shell.compositor, role.surface(), &shell.queue)?,
                CroppedSurface::new(globals, &shell.compositor, role.surface(), &shell.queue)?,
            ))
        })
        .flatten();
    let mut target = DamageSurface::new(Some(scale));

    if mode.is_some_and(|mode| mode == "copy") {
        target.alternate_scroll_buffers();
    }

    Ok(Window {
        dialog_surface: CroppedSurface::new(
            globals,
            &shell.compositor,
            role.surface(),
            &shell.queue,
        ),
        dialog_shapes: Shapes::default(),
        dialog_card: None,
        overlay_layer: Layer::All,
        activation,
        cursor_shapes,
        frost: shell.frost(globals),
        frost_region: stilra_app::FrostRegion::default(),
        role,
        shell,
        target,
        viewport,
        shapes: Shapes::default(),
        first_frame: FirstFrame::Unconfigured,
        awaiting_frame: false,
        closed: false,
        maximized: false,
        visibility: Visibility::Visible,
    })
}

wl::delegate_core!(App);
stilra_app::delegate_frost!(App);
wl::delegate_activation!(App);
wl::delegate_registry!(App);
wl::delegate_scaling!(App);
wl::delegate_xdg!(App);
wl::delegate_seat!(App);
delegate_noop!(App: ignore WlSubcompositor);
delegate_noop!(App: ignore WlSubsurface);
delegate_noop!(App: ignore WpCursorShapeManagerV1);
delegate_noop!(App: ignore WpCursorShapeDeviceV1);

impl XdgHandler for App {
    type Key = Role;

    fn xdg_configure(&mut self, role: Role, configure: Configure) {
        if let Role::Properties(id) = role {
            self.configure_properties(id, configure.size);
            return;
        }

        if let Role::Menu(token) = role {
            let app = &mut self.0;
            if let Some(menu) = app.menu.as_mut().and_then(|menu| menu.for_token(token)) {
                menu.position = Some((configure.x, configure.y));
                menu.configured = true;
                app.trace.emit(format_args!(
                    "files-menu-ready width={} height={} child={} open={:?}",
                    menu.area.width,
                    menu.area.height,
                    matches!(
                        menu.data.kind,
                        super::menu::MenuKind::Applications
                            | super::menu::MenuKind::Editors
                            | super::menu::MenuKind::Sort
                    ),
                    menu.data.default_label
                ));
            }

            return;
        }

        self.configure_main(&configure);
    }

    fn xdg_close(&mut self, role: Role) {
        match role {
            Role::Main => self.window.closed = true,
            Role::Menu(token) => {
                let app = &mut self.0;
                if let Some(menu) = app.menu.as_mut() {
                    if menu.token == token {
                        app.menu = None;
                    } else if menu
                        .child
                        .as_ref()
                        .is_some_and(|child| child.token == token)
                    {
                        app.trace.emit(format_args!("files-submenu-close"));
                        menu.child = None;
                        menu.open = None;
                        menu.focus_child = false;
                        menu.damage.add(menu.area);
                    }
                }
            }
            Role::Properties(id) => self.close_properties(id),
        }
    }
}

impl ScaleHandler for App {
    type Key = Role;

    fn scale_changed(&mut self, role: Role, _: Scale) {
        match role {
            Role::Main => {
                self.reset_thumbnails();
                self.layout_pathbar();
                self.layout_network();
                self.drop_layout_changed();
                self.invalidate();
            }
            Role::Menu(token) => {
                if let Some(menu) = self.menu.as_mut().and_then(|menu| menu.for_token(token)) {
                    menu.damage.add(menu.area);
                }
            }
            Role::Properties(id) => self.damage_properties(id),
        }
    }
}

impl SeatHandler for App {
    type Key = Role;

    fn seat(&mut self) -> &mut Seat<Role> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<Role> {
        if self.window.role.surface() == surface {
            Some(Role::Main)
        } else if let Some(dialog) = self
            .properties
            .as_ref()
            .filter(|dialog| dialog.role.surface() == surface)
        {
            Some(Role::Properties(dialog.id))
        } else {
            self.menu
                .as_ref()
                .and_then(|menu| {
                    [Some(menu), menu.child.as_deref()]
                        .into_iter()
                        .flatten()
                        .find(|menu| menu.role.surface() == surface)
                })
                .map(|menu| Role::Menu(menu.token))
        }
    }

    fn pointer_event(&mut self, role: Role, event: PointerEvent) {
        match role {
            Role::Main => {
                if matches!(event, PointerEvent::Button { pressed: true, .. }) {
                    self.set_keyboard_navigation(false);
                }
                if !self.viewer_input(stilra_app::overlay::Input::Pointer(event))
                    && !self.dialog_move(event)
                    && !self.update_marquee(event)
                {
                    self.pointer(event);
                }
                if matches!(event, PointerEvent::Button { .. }) && !self.damage.is_empty() {
                    self.window.target.request_input_repaint();
                }
            }
            Role::Menu(token) => self.popup_pointer(token, event),
            Role::Properties(id) => self.properties_pointer(id, event),
        }
    }

    fn key_event(&mut self, role: Role, event: KeyEvent) {
        if role == Role::Main {
            self.set_keyboard_navigation(true);
        }

        if let Role::Properties(id) = role {
            self.properties_key(id, event);
        } else if !self.viewer_input(stilra_app::overlay::Input::Key(event)) {
            self.key(event);
        }

        if role == Role::Main && !event.repeated && !self.damage.is_empty() {
            self.window.target.request_input_repaint();
        }
    }

    fn modifiers_changed(&mut self, role: Role, mods: KeyMods) {
        self.input.mods = mods;
        self.update_drop_action();

        if let Role::Properties(id) = role {
            self.damage_properties(id);
            return;
        }

        if let Some(menu) = &mut self.menu {
            menu.follow_shift(mods.shift());
        }

        if let Some(menu) = &mut self.menu
            && menu.keyboard_focus.replace(role).is_none()
        {
            menu.damage.add(menu.area);
        }

        if role == Role::Main {
            self.enter_keyboard();
        }
    }

    fn keyboard_leave(&mut self, role: Role) {
        self.leave_keyboard(role);
    }
}
