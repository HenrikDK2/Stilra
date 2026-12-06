#[path = "screen/paint.rs"]
mod paint;
#[path = "screen/rail.rs"]
mod rail;
#[path = "screen/reflow.rs"]
mod reflow;
use crate::{
    Content, Result, State,
    config::Config,
    damage,
    paint::{Painter, Shapes},
    widgets::Rail,
};

use stilra_ui::{
    Scale,
    interact::{Change, Focus, Interact},
};

use wayland_client::{
    Proxy, QueueHandle,
    protocol::{wl_compositor::WlCompositor, wl_surface::WlSurface},
};

use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    KeyboardInteractivity, ZwlrLayerSurfaceV1,
};

pub struct Screen {
    blur: Option<crate::blur::Effect>,
    /// Part of the open detail card under the pointer.
    pub card_hit: Option<crate::drawer::CardHit>,
    pub options: crate::details::Options,
    pub drawer_click: Option<crate::drawer::Hit>,
    /// Slider row held by the pointer, and the last level sent while dragging it.
    pub slider_drag: Option<(usize, u8)>,
    pub commands: Vec<crate::drawer::Command>,
    /// Rail clicks waiting for the main loop (workspace switch, app launch or focus).
    pub rail_actions: Vec<crate::rail_actions::RailAction>,
    pub control_values: [crate::drawer::Value; crate::drawer::CONTROLS.len()],
    pub calendar: crate::calendar::Calendar,
    /// Whether the rail clock is painted as the calendar popup owner.
    clock_open: bool,
    /// Dashboard glass painted last; a change repaints the surface.
    glass: stilra_ui::Rect,
    /// Context menu of an app tile while its popup is open.
    pub app_menu: Option<crate::app_menu::AppMenu>,
    pub tray_commands: Vec<crate::tray::Command>,
    pub tray_tips: Vec<(stilra_tray::ItemId, String, String)>,
    /// App tile under the pointer, waiting for the tooltip delay.
    pub tip_hover: Option<usize>,
    /// The tooltip timer must be restarted or cancelled.
    pub tip_arm: bool,
    /// Scroll distance gathered towards the next step.
    pub scroll_total: f64,
    pub tip: Option<crate::app_tip::Tip>,
    pub drawer_pointer: Interact,
    pub drawer_focus: Focus,
    pub tiles: crate::drawer::Tiles,
    pub session_actions: crate::drawer::Header,
    /// The detail card under its dashboard row and its height animation.
    pub expand: crate::drawer::Expand,
    /// Battery level and charging state shown in the dashboard header.
    pub battery: Option<(u8, bool)>,
    pub detail: Option<crate::popup::Detail>,
    /// Live capture sessions, shown on the LIVE chip.
    pub live_count: u16,
    pub popup: Option<crate::popup::Popup>,
    pub drawer: Option<stilra_panel_protocol::panel::wm_panel_v1::Origin>,
    pub surface: Option<WlSurface>,
    pub(crate) role: Option<ZwlrLayerSurfaceV1>,
    pub logical: (u32, u32),
    /// Scale the surface is drawn at: the compositor's preferred one, else the output's.
    pub scale: Scale,
    pub rail: Option<Rail>,
    pixels: Vec<u32>,
    pub dirty: Vec<bool>,
    reflow: stilra_ui::retained::Repaint,
    shapes: Shapes,
    /// Kept across popups, which open and close on every hover change.
    pub popup_shapes: Shapes,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            blur: None,
            card_hit: None,
            options: Default::default(),
            drawer_click: None,
            slider_drag: None,
            commands: Vec::new(),
            rail_actions: Vec::new(),
            control_values: Default::default(),
            calendar: crate::calendar::Calendar::new(panel_system::Date {
                year: 1970,
                month: 1,
                day: 1,
            }),
            clock_open: false,
            glass: Default::default(),
            app_menu: None,
            tray_commands: Vec::new(),
            tray_tips: Vec::new(),
            tip_hover: None,
            tip_arm: false,
            scroll_total: 0.,
            tip: None,
            drawer_pointer: Interact::default(),
            drawer_focus: Focus::default(),
            tiles: crate::drawer::Tiles::all(),
            session_actions: crate::drawer::Header::default(),
            expand: Default::default(),
            battery: None,
            detail: None,
            live_count: 0,
            popup: None,
            drawer: None,
            surface: None,
            role: None,
            logical: (0, 0),
            scale: Scale::ONE,
            rail: None,
            pixels: vec![],
            dirty: vec![],
            reflow: Default::default(),
            shapes: Shapes::default(),
            popup_shapes: Shapes::default(),
        }
    }
}

impl stilra_app::OutputModel for Screen {
    type History = Option<stilra_ui::Damage>;

    // Panel updates layout in the configure and scale handlers, preserving shapes
    // on width-only changes. LayerViews resets the underlying slot histories.
    fn reset(&mut self) {}
}

impl Screen {
    pub fn resize(&self, drawer: bool) {
        if let (Some(surface), Some(role)) = (&self.surface, &self.role) {
            role.set_size(if drawer { 404 } else { 72 }, 0);
            surface.commit()
        }
    }

    /// Keeps the blur region on the glass; the next paint commits it.
    pub fn sync_blur(
        &mut self,
        blur: &crate::blur::Blur,
        compositor: &WlCompositor,
        queue: &QueueHandle<State>,
    ) {
        let Some(surface) = &self.surface else { return };

        if self.logical.1 != 0
            && blur.sync(&mut self.blur, surface, compositor, self.logical.1, queue)
            && let Some(dirty) = self.dirty.first_mut()
        {
            *dirty = true;
        }
    }

    pub fn set_drawer(
        &mut self,
        origin: Option<stilra_panel_protocol::panel::wm_panel_v1::Origin>,
    ) {
        if self.drawer == origin {
            return;
        }

        let resize = self.drawer.is_some() != origin.is_some();
        self.answer_pairing(false);
        self.detail = None;
        self.drawer = origin;
        self.expand = Default::default();
        self.drawer_focus = Focus::default();
        self.drawer_pointer = Interact::default();
        self.card_hit = None;
        self.drawer_click = None;
        self.slider_drag = None;

        if resize {
            self.resize(origin.is_some());
        } else if let Some(rail) = &self.rail {
            self.dirty[rail.widgets.len() + 1] = true;
            self.dirty[rail.widgets.len()] = true;

            for (i, widget) in rail.widgets.iter().enumerate() {
                if matches!(widget.kind, crate::widgets::Kind::Status(_)) {
                    self.dirty[i + 1] = true;
                }
            }
        }
    }

    pub fn close_drawer(&mut self) {
        if self.drawer.is_some()
            && let Some(role) = &self.role
            && role.version() >= 4
        {
            role.set_keyboard_interactivity(KeyboardInteractivity::None);
        }

        self.set_drawer(None);
    }

    pub fn reset(&mut self) {
        self.shapes = Shapes::default();
        self.popup_shapes = Shapes::default();

        self.rail = None
    }

    /// Adopts the configured surface size. Shapes depend on the surface height, not its
    /// width, so opening or closing the drawer keeps them; the buffers and rail layout
    /// are rebuilt for the new size.
    pub fn set_logical_size(&mut self, width: u32, height: u32) {
        if self.logical == (width, height) {
            return;
        }

        let height_changed = self.logical.1 != height;
        self.logical = (width, height);

        if height_changed {
            self.reset();
        } else {
            self.rail = None;
        }
    }

    pub fn set_scale(&mut self, scale: Scale) {
        if self.scale != scale {
            self.scale = scale;
            self.popup.take();
            self.reset();
        }
    }

    pub fn reload(&mut self, next: &Config, old: &Config) {
        if let Some(popup) = &mut self.popup {
            popup.dirty |=
                next.theme != old.theme || next.font != old.font || next.mono != old.mono;
        }

        if next.icon_theme != old.icon_theme {
            self.reset();
            return;
        }

        let Some(rail) = &self.rail else { return };

        if self.drawer.is_some() && next.iso != old.iso {
            self.dirty[rail.widgets.len() + 1] = true;
        }

        if next.theme != old.theme || next.font != old.font || next.mono != old.mono {
            self.dirty[0] = true;
            return;
        }

        if old.clock12 != next.clock12 {
            self.invalidate_clock();
        }
    }
}
