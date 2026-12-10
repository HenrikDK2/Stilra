use stilra_app::{
    CroppedSurface, DamageSurface, DesktopShell, ScrollViewport, Size,
    ui::{Rect, Shapes},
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

pub(super) const DEFAULT_SIZE: Size = Size::new(1240, 780);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Main,
    Menu(u64),
    Properties(u64),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FirstFrame {
    Unconfigured,
    Configured,
    Submitted,
    Presented,
}

pub(super) struct Window {
    pub dialog_surface: Option<CroppedSurface>,
    pub dialog_shapes: Shapes,
    pub dialog_card: Option<Rect>,
    /// What the last paint drew of the open modals on the main surface: `Scrim` when their
    /// cards went to the glass layer.
    pub overlay_layer: Layer,
    pub activation: Option<wl::activation::Activation<App>>,
    pub cursor_shapes: Option<WpCursorShapeManagerV1>,
    pub frost: stilra_app::Frost,
    pub frost_region: stilra_app::FrostRegion,
    pub role: wl::Window,
    pub shell: DesktopShell<App>,
    pub target: DamageSurface,
    pub viewport: Option<ScrollViewport>,
    pub shapes: Shapes,
    pub first_frame: FirstFrame,
    pub awaiting_frame: bool,
    pub closed: bool,
    pub maximized: bool,
}

impl Window {
    pub fn new(globals: &Globals, queue: QueueHandle<App>) -> Result<Self, Error> {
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
                Some(ScrollViewport::new(
                    CroppedSurface::new(globals, &shell.compositor, role.surface(), &shell.queue)?,
                    CroppedSurface::new(globals, &shell.compositor, role.surface(), &shell.queue)?,
                ))
            })
            .flatten();
        let mut target = DamageSurface::new(Some(scale));

        if mode.is_some_and(|mode| mode == "copy") {
            target.alternate_scroll_buffers();
        }

        Ok(Self {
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
            frost: stilra_app::Frost::bind(globals, &shell.compositor, &shell.queue),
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
        })
    }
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
            if let Some(menu) = self.menu.as_mut().and_then(|menu| menu.for_token(token)) {
                menu.configured = true;
                self.trace.emit(format_args!(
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

        let previous = (
            self.view_size,
            self.window.maximized,
            self.window.first_frame,
        );

        if configure.size.width > 0 {
            self.view_size.width = configure.size.width;
        }

        self.window.maximized = configure.states.contains(wl::xdg::State::Maximized);

        if configure.size.height > 0 {
            self.view_size.height = configure.size.height;
        }

        self.window.first_frame = self.window.first_frame.max(FirstFrame::Configured);

        // Focus changes configure only the activated state, which the window does not
        // draw: a relayout would repaint the whole window for nothing.
        if previous
            != (
                self.view_size,
                self.window.maximized,
                self.window.first_frame,
            )
        {
            self.relayout();
        }
    }

    fn xdg_close(&mut self, role: Role) {
        match role {
            Role::Main => self.window.closed = true,
            Role::Menu(token) => {
                if let Some(menu) = self.menu.as_mut() {
                    if menu.token == token {
                        self.menu = None;
                    } else if menu
                        .child
                        .as_ref()
                        .is_some_and(|child| child.token == token)
                    {
                        self.trace.emit(format_args!("files-submenu-close"));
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
        if matches!(role, Role::Main)
            && self.viewer_input(stilra_app::overlay::Input::Pointer(event))
        {
            return;
        }

        match role {
            Role::Main if !self.update_marquee(event) => self.pointer(event),
            Role::Main => {}
            Role::Menu(token) => self.popup_pointer(token, event),
            Role::Properties(id) => self.properties_pointer(id, event),
        }
    }

    fn key_event(&mut self, role: Role, event: KeyEvent) {
        if let Role::Properties(id) = role {
            self.properties_key(id, event);
        } else if !self.viewer_input(stilra_app::overlay::Input::Key(event)) {
            self.key(event);
        }
    }

    fn modifiers_changed(&mut self, role: Role, mods: KeyMods) {
        self.input.mods = mods;
        self.update_drop_action();

        if let Role::Properties(id) = role {
            self.damage_properties(id);
            return;
        }

        if let Some(menu) = &mut self.menu
            && menu.keyboard_focus.replace(role).is_none()
        {
            menu.damage.add(menu.area);
        }

        if role == Role::Main && !std::mem::replace(&mut self.input.keyboard_active, true) {
            self.trace.emit(format_args!("files-keyboard-main"));
            self.damage.add(self.layout.path);

            if self.input.sidebar_focused {
                self.damage.add(self.layout.sidebar);
            }

            self.queue_space();
            self.refresh_clipboard();
        }
    }

    fn keyboard_leave(&mut self, role: Role) {
        if let Role::Properties(id) = role {
            self.blur_properties(id);

            return;
        }

        if let Some(menu) = &mut self.menu
            && menu.keyboard_focus == Some(role)
        {
            menu.keyboard_focus = None;

            if let Some(edit) = menu.open_with.active_edit() {
                edit.stop_caret();
                menu.damage.add(menu.area);
            }
        }

        if role == Role::Main {
            self.cancel_marquee();
            self.input.keyboard_active = false;

            self.input.sidebar_action = false;

            if self.input.sidebar_focused {
                self.damage.add(self.layout.sidebar);
            }

            if self.menu.is_none()
                && let Some((target, edit)) = self.focused_text_edit()
            {
                edit.stop_caret();
                self.text_edit_changed(target);
            }

            self.blur_operation_sheet();
        }
    }
}
