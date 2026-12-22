#[path = "screen/drop.rs"]
mod dock_drop;
#[path = "screen/first_icons.rs"]
mod first_icons;
#[path = "screen/paint.rs"]
mod paint;
#[path = "screen/rail.rs"]
mod rail;
#[path = "screen/reflow.rs"]
mod reflow;
use crate::{Content, config::Config, damage, widgets::Rail};

use stilra_ui::{
    Painter, Scale, Shapes,
    interact::{Change, Focus, PointerFeedback},
};

use wayland_client::{Proxy, protocol::wl_surface::WlSurface};

use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    KeyboardInteractivity, ZwlrLayerSurfaceV1,
};

pub struct Screen {
    frost_region: stilra_app::FrostRegion,
    /// Part of the open detail card under the pointer.
    pub card_hit: Option<crate::drawer::CardHit>,
    pub card_drag: Option<(usize, crate::details::LevelTarget, u8)>,
    pub options: crate::details::Options,
    pub drawer_click: Option<crate::drawer::Hit>,
    /// Slider row held by the pointer, and the last level sent while dragging it.
    pub slider_drag: Option<(usize, u8)>,
    pub playback: crate::drawer::MediaState,
    pub commands: Vec<crate::drawer::Command>,
    /// Rail clicks waiting for the main loop (workspace switch, app launch or focus).
    pub rail_actions: Vec<crate::rail_actions::RailAction>,
    pub control_values: [crate::drawer::Value; crate::drawer::CONTROLS.len()],
    pub(crate) zerotier: crate::zerotier::Panel,
    pub calendar: crate::calendar::Calendar,
    /// Popup waiting for the drawer's closing frame.
    pub(crate) after_drawer: Option<crate::popup::Detail>,
    /// Whether the rail clock is painted as the calendar popup owner.
    clock_open: bool,
    /// Dashboard glass painted last; a change repaints the surface.
    glass: stilra_ui::Rect,
    pub(crate) section_motion: crate::drawer::Expand,
    pub(crate) section_closing: bool,
    /// Context menu of an app tile while its popup is open.
    pub app_menu: Option<crate::app_menu::AppMenu>,
    pub tray_commands: Vec<crate::tray::Command>,
    pub(crate) tray_press: Option<crate::tray::Press>,
    pub tray_tips: Vec<(stilra_tray::ItemId, String, String)>,
    /// App tile under the pointer, waiting for the tooltip delay.
    pub tip_hover: Option<usize>,
    /// The tooltip timer must be restarted or cancelled.
    pub tip_arm: bool,
    /// Scroll distance gathered towards the next step.
    pub scroll_total: f64,
    pub tip: Option<crate::app_tip::Tip>,
    pub previews: Option<crate::previews::Previews>,
    /// Toplevel handle the compositor was last asked to peek (0 = none).
    pub(crate) peek_sent: u32,
    pub drawer_pointer: PointerFeedback<crate::drawer::Hit>,
    pub card_pointer: PointerFeedback<crate::drawer::CardHit>,
    pub drawer_focus: Focus,
    pub tiles: crate::drawer::Tiles,
    pub session_actions: crate::drawer::Header,
    /// The detail card under its dashboard row and its height animation.
    pub expand: crate::drawer::Expand,
    /// Battery level and charging state shown in the dashboard header.
    pub battery: Option<(u8, bool)>,
    pub usage: stilra_os::usage::Usage,
    pub detail: Option<crate::popup::Detail>,
    /// Live capture sessions, shown on the LIVE chip.
    pub live_count: u16,
    pub popup: Option<crate::popup::Popup>,
    pub drawer: Option<crate::drawer::View>,
    pub surface: Option<WlSurface>,
    pub(crate) role: Option<ZwlrLayerSurfaceV1>,
    pub logical: (u32, u32),
    /// Scale the surface is drawn at: the compositor's preferred one, else the output's.
    pub scale: Scale,
    pub rail: Option<Rail>,
    pub(crate) dock_preview: crate::dock_drop::Preview,
    pixels: Vec<u32>,
    pub dirty: Vec<bool>,
    launch_damage: stilra_ui::Damage,
    pointer_paint: PointerPaint,
    reflow: stilra_ui::retained::Repaint,
    shapes: Shapes,
    /// Kept across popups, which open and close on every hover change.
    pub popup_shapes: Shapes,
}

#[derive(Default)]
struct PointerPaint {
    drawer: rail::DrawerFeedback,
    rail_pending: bool,
    drawer_pending: bool,
    motion: stilra_app::pointer::Motion,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            frost_region: Default::default(),
            card_hit: None,
            card_drag: None,
            options: Default::default(),
            drawer_click: None,
            slider_drag: None,
            playback: Default::default(),
            commands: Vec::new(),
            rail_actions: Vec::new(),
            control_values: Default::default(),
            zerotier: Default::default(),
            calendar: crate::calendar::Calendar::new(panel_system::Date {
                year: 1970,
                month: 1,
                day: 1,
            }),
            after_drawer: None,
            clock_open: false,
            glass: Default::default(),
            section_motion: Default::default(),
            section_closing: false,
            app_menu: None,
            tray_commands: Vec::new(),
            tray_press: None,
            tray_tips: Vec::new(),
            tip_hover: None,
            tip_arm: false,
            scroll_total: 0.,
            tip: None,
            previews: None,
            peek_sent: 0,
            drawer_pointer: Default::default(),
            card_pointer: Default::default(),
            drawer_focus: Focus::default(),
            tiles: crate::drawer::Tiles::all(),
            session_actions: crate::drawer::Header::default(),
            expand: Default::default(),
            battery: None,
            usage: Default::default(),
            detail: None,
            live_count: 0,
            popup: None,
            drawer: None,
            surface: None,
            role: None,
            logical: (0, 0),
            scale: Scale::ONE,
            rail: None,
            dock_preview: Default::default(),
            pixels: vec![],
            dirty: vec![],
            launch_damage: Default::default(),
            pointer_paint: Default::default(),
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
    fn resize(&self, view: Option<crate::drawer::View>) {
        if let (Some(surface), Some(role)) = (&self.surface, &self.role) {
            use crate::{drawer::View, popup::Control};

            let width = match view {
                Some(View::Dashboard) => crate::drawer::DASHBOARD_SURFACE,
                Some(View::Section(Control::Volume)) => crate::drawer::DASHBOARD_SURFACE,
                Some(View::Section(_)) => crate::drawer::SECTION_SURFACE,
                None => 72,
            };

            let shadow = if view.is_some() {
                crate::drawer::POPOVER_SHADOW as u32
            } else {
                0
            };
            role.set_size(width as u32 + shadow, 0);
            surface.commit()
        }
    }

    pub fn set_drawer(&mut self, view: Option<crate::drawer::View>) {
        self.after_drawer = None;

        if self.drawer == view {
            if std::mem::take(&mut self.section_closing)
                && let Some(full) = self.dirty.first_mut()
            {
                *full = true;
            }

            return;
        }

        self.tip_hovered(None);
        self.answer_pairing(false);
        self.end_bluetooth_scan();
        self.detail = None;
        self.drawer = view;
        self.section_motion = Default::default();
        self.section_closing = false;
        self.expand = Default::default();
        self.drawer_focus = Focus::default();
        self.drawer_pointer = Default::default();
        self.card_pointer = Default::default();
        self.card_hit = None;
        self.card_drag = None;
        self.drawer_click = None;
        self.slider_drag = None;
        self.playback = Default::default();

        self.resize(view);

        if let Some(full) = self.dirty.first_mut() {
            *full = true;
        }
    }

    /// The Bluetooth section is left: nobody sees what a scan would still find.
    fn end_bluetooth_scan(&mut self) {
        use crate::{
            details::Action,
            drawer::{Command, View},
            popup::Control,
        };

        if self.drawer == Some(View::Section(Control::Bluetooth)) {
            self.commands
                .push(Command::Choose(Action::Discovery(false)));
        }
    }

    pub fn close_drawer(&mut self) {
        self.after_drawer = None;

        if self.drawer.is_some() {
            self.section_closing = true;
            self.answer_pairing(false);

            if let Some(full) = self.dirty.first_mut() {
                *full = true;
            }

            return;
        }

        self.finish_drawer();
    }

    fn finish_drawer(&mut self) {
        let next = self.after_drawer.take();

        if self.drawer.is_some() && next.is_none() {
            self.return_popup_keyboard_focus();
        }

        self.set_drawer(None);

        if next.is_some() {
            self.detail = next;
        }
    }

    pub(crate) fn return_popup_keyboard_focus(&self) {
        if self
            .rail
            .as_ref()
            .is_none_or(|rail| rail.focus.current().is_none())
            && let (Some(surface), Some(role)) = (&self.surface, &self.role)
            && role.version() >= 4
        {
            // Return keyboard input to the previous surface unless the rail owns focus.
            role.set_keyboard_interactivity(KeyboardInteractivity::None);
            surface.commit();
            role.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
            surface.commit();
        }
    }

    pub fn reset(&mut self) {
        self.tray_press = None;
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
            self.options.refresh_rows = true;
            self.popup.take();
            self.reset();
        }
    }

    /// Fallback fonts arrived: repaint all text.
    pub fn fonts_changed(&mut self) {
        if let Some(menu) = &mut self.app_menu {
            menu.stack.invalidate_layout();
        }
        if let Some(popup) = &mut self.popup {
            popup.dirty = true;
        }

        if self.rail.is_some() {
            self.dirty[0] = true;
        }
    }

    pub fn reload(&mut self, next: &Config, old: &Config) {
        if next.font != old.font || next.mono != old.mono {
            self.fonts_changed();
        }
        if let Some(popup) = &mut self.popup {
            popup.dirty |= next.theme != old.theme
                || next.dock_motion != old.dock_motion
                || popup.detail == crate::popup::Detail::Calendar && next.iso != old.iso;
        }

        if next.icon_theme != old.icon_theme {
            self.options.refresh_rows = true;
            self.reset();
            return;
        }

        let Some(rail) = &self.rail else { return };

        if next.dock_motion != old.dock_motion {
            self.dirty[0] = true;
        }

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
