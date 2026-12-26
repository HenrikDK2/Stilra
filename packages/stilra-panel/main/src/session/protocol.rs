mod monitors;

use crate::{
    Result, Screen, dashboard::drawer, dashboard::live, input, session::desktop, status::services,
};
use std::path::PathBuf;
use stilra_app::{Frost, LayerViews, Mailbox, Runtime};
use stilra_wlclient::{Globals, LayerHandler, OutputHandler, Outputs, Size};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::GlobalListContents,
    protocol::{
        wl_compositor::WlCompositor,
        wl_registry, wl_seat,
        wl_shm::{Format, WlShm},
    },
};

use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::KeyboardInteractivity;

stilra_wlclient::delegate_core!(State);
stilra_app::delegate_frost!(State);
stilra_wlclient::delegate_activation!(State);
stilra_wlclient::delegate_layer!(State);
wayland_client::delegate_dispatch!(State:
    [wayland_client::protocol::wl_output::WlOutput: u32] => Outputs);

type DockLaunch = (String, u64, Option<PathBuf>);

pub(crate) struct State {
    pub(crate) cursor_shapes:
        Option<stilra_wlclient::cursor_shapes::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
    pub(crate) activation: Option<stilra_wlclient::activation::Activation<State>>,
    pub(crate) frost: Frost,
    pub(crate) desktop: desktop::Desktop,
    pub(crate) dock_launches: Mailbox<DockLaunch>,
    pub(crate) zerotier: crate::zerotier::Service,
    pub(crate) live: live::Capture,
    pub(crate) panel: Option<stilra_wlclient::panel_protocol::panel::wm_panel_v1::WmPanelV1>,
    /// Name of the primary output, as the compositor announced it.
    pub(crate) primary: String,
    pub(crate) focused_output: String,
    pub(crate) color: services::Color,
    /// Media players, tray items or streams changed since the sound card listed apps.
    pub(crate) sound_apps_stale: bool,
    pub(crate) session_actions: drawer::Header,
    pub(crate) resources: crate::dashboard::resources::Resources,
    pub(crate) compositor: WlCompositor,
    pub(crate) xdg: Option<wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase>,
    pub(crate) shm: WlShm,
    pub(crate) scaling: stilra_wlclient::Scaling,
    pub(crate) screens: LayerViews<Screen>,
    pub(crate) seat: stilra_wlclient::Seat<input::SurfaceKey>,
    pub(crate) text_queue: QueueHandle<Self>,
    pub(crate) clipboard_poll: std::sync::Arc<stilra_wlclient::Poll>,
    pub(crate) clipboard_manager:
        Option<wayland_client::protocol::wl_data_device_manager::WlDataDeviceManager>,
    pub(crate) text_clipboard: Option<stilra_app::text_field::Clipboard>,
    pub(crate) dock_drop: Option<crate::rail::drop::DockDrop>,
    pub(crate) field_text: Option<stilra_ui::Text>,
    seat_name: Option<u32>,
}

impl State {
    pub(crate) fn watch_dock_launches(
        runtime: &mut Runtime<'_, Self>,
    ) -> Result<Mailbox<DockLaunch>> {
        runtime.model_mailbox(
            |state: &mut Self, (app_id, first_window, app_image): DockLaunch| {
                state
                    .desktop
                    .local_launch_started(app_id, first_window, app_image);
            },
        )
    }

    pub(crate) fn new(
        globals: &Globals,
        queue: &QueueHandle<Self>,
        dock_launches: Mailbox<DockLaunch>,
    ) -> Result<Self> {
        let compositor = globals.bind(queue, 4)?;
        let mut state = Self {
            cursor_shapes: globals.try_bind(queue, 1),
            activation: stilra_wlclient::activation::Activation::bind(globals, queue),
            frost: Frost::bind(globals, &compositor, queue),
            desktop: Default::default(),
            dock_launches,
            zerotier: Default::default(),
            live: live::Capture::new(),
            panel: None,
            primary: String::new(),
            focused_output: String::new(),
            color: Default::default(),
            sound_apps_stale: false,
            session_actions: Default::default(),
            resources: Default::default(),
            compositor,
            xdg: None,
            shm: globals.bind(queue, 1)?,
            scaling: stilra_wlclient::Scaling::bind(globals, queue),
            screens: LayerViews::bind_format(globals, queue, Format::Argb8888)?,
            seat: Default::default(),
            text_queue: queue.clone(),
            text_clipboard: None,
            clipboard_poll: std::sync::Arc::new(stilra_wlclient::Poll::new()?),
            clipboard_manager: None,
            dock_drop: None,
            field_text: None,
            seat_name: None,
        };

        let registry = globals.list().registry();
        globals.list().contents().with_list(|list| {
            for global in list {
                state.bind_panel_global(
                    registry,
                    global.name,
                    &global.interface,
                    global.version,
                    queue,
                );
            }
        });

        state.clipboard_manager = globals.try_bind(queue, 3);
        state.restore_seat_devices()?;

        Ok(state)
    }

    pub fn bind_panel_global(
        &mut self,
        registry: &wl_registry::WlRegistry,
        name: u32,
        interface: &str,
        version: u32,
        queue: &QueueHandle<Self>,
    ) {
        match interface {
            "wl_seat" if !self.seat.is_attached() => {
                self.seat_name = Some(name);
                let seat = registry.bind::<wl_seat::WlSeat, _, _>(name, version.min(5), queue, ());
                self.desktop.set_seat(seat.clone());
                self.seat.attach(seat);
                if let Err(error) = self.restore_seat_devices() {
                    stilra_log::warn!("action", "cannot restore clipboard: {error}");
                }
            }
            "xdg_wm_base" => self.xdg = Some(registry.bind(name, version.min(3), queue, ())),
            _ => crate::session::desktop::bind(self, registry, name, interface, version, queue),
        }
    }

    fn remove_view(&mut self, id: u32) {
        if let Some(screen) = self.screens.get_mut(id) {
            screen.popup.take();
        }

        self.screens.remove(id);
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        data: &GlobalListContents,
        connection: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        match &event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => state.bind_panel_global(registry, *name, interface, *version, queue),
            wl_registry::Event::GlobalRemove { name } if state.seat_name == Some(*name) => {
                stilra_wlclient::seat::remove(state);
                state.seat_name = None;
                state.text_clipboard = None;
                state.desktop.clear_seat();
                state.detach_dock_device();
            }
            _ => (),
        }

        <Outputs as Dispatch<_, _, State>>::event(state, registry, event, data, connection, queue);
    }
}

impl OutputHandler for State {
    fn outputs(&mut self) -> &mut Outputs {
        self.screens.outputs()
    }

    fn output_changed(&mut self, id: u32) {
        self.screens.changed(id);
    }

    fn output_removed(&mut self, id: u32) {
        self.remove_view(id);
    }
}

impl LayerHandler for State {
    type Key = u32;

    fn layer_configure(&mut self, id: u32, size: Size) {
        let Some(layer) = self.screens.layer(id) else {
            return;
        };

        let (surface, role) = (layer.surface().clone(), layer.role().clone());
        let Some(screen) = self.screens.get_mut(id) else {
            return;
        };

        if screen.surface.is_none() {
            if role.version() >= 4 {
                role.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
            }

            screen.surface = Some(surface);
            screen.role = Some(role);
        }

        screen.set_logical_size(size.width, size.height);
        self.screens.configure(id, size);
    }

    fn layer_closed(&mut self, id: u32) {
        self.remove_view(id);
    }
}

/// Frame callback of a popup commit, requested in measure mode only.
pub struct PopupFrame(pub Option<(i32, bool)>);

impl Dispatch<wayland_client::protocol::wl_callback::WlCallback, PopupFrame> for State {
    fn event(
        _: &mut Self,
        _: &wayland_client::protocol::wl_callback::WlCallback,
        _: wayland_client::protocol::wl_callback::Event,
        frame: &PopupFrame,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        eprintln!("popup-frame-ready");
        if let Some((top, hovered)) = frame.0 {
            eprintln!("preview-frame {top} {hovered}");
        }
    }
}

/// A measured commit and the drawer edge it painted, if any.
pub struct MeasuredFrame(Option<i32>, Option<bool>);

impl MeasuredFrame {
    pub fn new(edge: Option<i32>, screen: &Screen) -> Self {
        let dashboard = match screen.drawer {
            None => Some(false),
            Some(crate::dashboard::drawer::View::Dashboard)
                if !screen.section_closing
                    && !screen.section_motion.moving()
                    && screen.drawer_layout().glass.height > 0 =>
            {
                Some(true)
            }
            _ => None,
        };
        Self(edge, dashboard)
    }
}

impl Dispatch<wayland_client::protocol::wl_callback::WlCallback, MeasuredFrame> for State {
    fn event(
        state: &mut Self,
        _: &wayland_client::protocol::wl_callback::WlCallback,
        _: wayland_client::protocol::wl_callback::Event,
        frame: &MeasuredFrame,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        eprintln!("panel-frame-ready");
        if let Some(dashboard) = frame.1
            && stilra_sys::test_var!("WM_PANEL_MEASURE").is_some_and(|v| v == "stress")
        {
            state.report_rail(dashboard);
        }

        if let Some(y) = frame.0 {
            eprintln!("drawer-glass {y}");
        }
    }
}

impl State {
    /// Single-output stress session. Only numeric geometry and state cross the pipe.
    fn report_rail(&self, dashboard: bool) {
        use crate::rail::widgets::Kind;
        let Some(active) = self.desktop.active_number() else {
            return;
        };
        let Some(rail) = self
            .screens
            .iter()
            .find_map(|(_, screen)| screen.rail.as_ref())
        else {
            return;
        };
        let tile = rail
            .widgets
            .iter()
            .find_map(|widget| match widget.kind {
                Kind::Dock(app) if !widget.overflow && app.count > 0 => {
                    Some(widget.rect.center().1)
                }
                _ => None,
            })
            .unwrap_or(0);
        let mut centers = self.desktop.sketch[active - 1]
            .iter()
            .filter(|r| r.width > 0 && r.height > 0)
            .map(|r| r.center());
        let (x, y) = centers.next().unwrap_or_default();
        let (u, v) = centers.find(|&center| center != (x, y)).unwrap_or_default();
        let windows = self.desktop.window_count();
        eprintln!("rail-frame {active} {dashboard} {tile} {x} {y} {u} {v} {windows}");
    }
}
