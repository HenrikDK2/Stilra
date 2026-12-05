mod paint;
use crate::{
    Content, Result, State,
    scale::ScaleTarget,
    buffer::Slot,
    config::Config,
    damage,
    paint::{Painter, Shapes},
    widgets::Rail,
};

use stilra_ui::{
    Scale,
    interact::{Change, Focus, Interact},
};
use stilra_wlclient::{Scaling, Size, SurfaceScale};
use wayland_client::{
    Proxy, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer, wl_compositor::WlCompositor, wl_output::WlOutput, wl_shm::WlShm,
        wl_surface::WlSurface,
    },
};

use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

pub struct Screen {
    blur: Option<crate::blur::Effect>,
    pub option_hover: Option<usize>,
    pub options: crate::details::Options,
    pub drawer_click: Option<crate::drawer::Hit>,
    /// Slider row held by the pointer, and the last level sent while dragging it.
    pub slider_drag: Option<(usize, u8)>,
    pub commands: Vec<crate::drawer::Command>,
    /// Rail clicks waiting for the main loop (workspace switch, app launch or focus).
    pub rail_actions: Vec<crate::rail_actions::RailAction>,
    pub control_values: [crate::drawer::Value; crate::drawer::CONTROLS.len()],
    pub output_width: i32,
    pub calendar: crate::calendar::Calendar,
    /// Whether the rail clock is painted as the calendar popup owner.
    clock_open: bool,
    /// Dashboard glass painted last; a change repaints the surface.
    glass: stilra_ui::Rect,
    /// Context menu of an app tile while its popup is open.
    pub app_menu: Option<crate::app_menu::AppMenu>,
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
    pub detail: Option<crate::popup::Detail>,
    /// Live capture sessions, shown on the LIVE chip.
    pub live_count: u16,
    pub popup: Option<crate::popup::Popup>,
    pub drawer: Option<stilra_panel_protocol::panel::wm_panel_v1::Origin>,
    output: WlOutput,
    pub surface: Option<WlSurface>,
    pub(crate) role: Option<ZwlrLayerSurfaceV1>,
    pub logical: (u32, u32),
    /// Scale the surface is drawn at: the compositor's preferred one, else the output's.
    pub scale: Scale,
    /// Integer scale of the output, used until the compositor reports a preferred one.
    pub output_scale: Scale,
    surface_scale: Option<SurfaceScale>,
    pub rail: Option<Rail>,
    slots: Vec<Slot>,
    pixels: Vec<u32>,
    pub dirty: Vec<bool>,
    shapes: Shapes,
    /// Kept across popups, which open and close on every hover change.
    pub popup_shapes: Shapes,
}

impl Screen {
    pub fn new(output: WlOutput) -> Self {
        Self {
            blur: None,
            option_hover: None,
            options: Default::default(),
            drawer_click: None,
            slider_drag: None,
            commands: Vec::new(),
            rail_actions: Vec::new(),
            control_values: Default::default(),
            output_width: 0,
            calendar: crate::calendar::Calendar::new(panel_system::Date {
                year: 1970,
                month: 1,
                day: 1,
            }),
            clock_open: false,
            glass: Default::default(),
            app_menu: None,
            tip_hover: None,
            tip_arm: false,
            scroll_total: 0.,
            tip: None,
            drawer_pointer: Interact::default(),
            drawer_focus: Focus::default(),
            tiles: crate::drawer::Tiles::all(),
            detail: None,
            live_count: 0,
            popup: None,
            drawer: None,
            output,
            surface: None,
            role: None,
            logical: (0, 0),
            scale: Scale::ONE,
            output_scale: Scale::ONE,
            surface_scale: None,
            rail: None,
            slots: vec![],
            pixels: vec![],
            dirty: vec![],
            shapes: Shapes::default(),
            popup_shapes: Shapes::default(),
        }
    }

    pub fn create(
        &mut self,
        id: u32,
        compositor: &WlCompositor,
        shell: &ZwlrLayerShellV1,
        scaling: &Scaling,
        queue: &QueueHandle<State>,
    ) {
        let surface = compositor.create_surface(queue, ());
        let surface_scale = SurfaceScale::new(scaling, &surface, queue, ScaleTarget::Rail(id));
        surface_scale.set_fallback(self.output_scale);
        self.scale = surface_scale.scale();
        self.surface_scale = Some(surface_scale);
        let role = shell.get_layer_surface(
            &surface,
            Some(&self.output),
            Layer::Top,
            "panel".into(),
            queue,
            id,
        );
        role.set_anchor(Anchor::Left | Anchor::Top | Anchor::Bottom);
        role.set_margin(8, 8, 8, 8);
        // The compositor adds the anchored margin to the exclusive distance.
        role.set_exclusive_zone(72);

        if role.version() >= 4 {
            role.set_keyboard_interactivity(KeyboardInteractivity::OnDemand)
        }

        self.surface = Some(surface);
        self.role = Some(role);
        self.resize(false);
    }

    pub fn resize(&self, drawer: bool) {
        if let (Some(surface), Some(role)) = (&self.surface, &self.role) {
            role.set_size(if drawer { 412 } else { 72 }, 0);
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
        self.detail = None;
        self.drawer = origin;
        self.drawer_focus = Focus::default();
        self.drawer_pointer = Interact::default();

        if resize {
            if origin.is_none()
                && let Some(role) = &self.role
                && role.version() >= 4
            {
                role.set_keyboard_interactivity(KeyboardInteractivity::None);
            }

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

    /// The output's integer scale: what the surface uses until the compositor
    /// prefers a fractional one.
    pub fn set_output_scale(&mut self, factor: i32) {
        self.output_scale = Scale::from_integer(factor);

        if let Some(scale) = &self.surface_scale {
            scale.set_fallback(self.output_scale);
        }

        self.sync_scale();
    }

    /// Adopts the surface's current scale; a change drops the popup and every
    /// buffer, so the next paint redraws at the new size. Returns whether it changed.
    pub fn sync_scale(&mut self) -> bool {
        let scale = self.surface_scale.as_ref().map_or(self.output_scale, SurfaceScale::scale);

        if scale == self.scale {
            return false;
        }

        self.scale = scale;
        self.popup.take();
        self.reset();

        true
    }

    /// Tells the surface its logical size, before a commit with a buffer at `self.scale`.
    pub(crate) fn place_buffer(&self, surface: &WlSurface, logical: Size) {
        match &self.surface_scale {
            Some(scale) => scale.place(surface, logical),
            None if surface.version() >= 3 => surface.set_buffer_scale(self.scale.ceil()),
            None => (),
        }
    }

    pub fn reset(&mut self) {
        self.slots.clear();
        self.shapes = Shapes::default();
        self.popup_shapes = Shapes::default();

        self.rail = None
    }

    /// Adopts the configured surface size. Shapes depend on the surface height, not its
    /// width, so opening or closing the drawer keeps them; the buffers and rail layout
    /// are rebuilt for the new size.
    pub fn set_logical_size(&mut self, width: u32, height: u32) {
        let height_changed = self.logical.1 != height;
        self.logical = (width, height);

        if height_changed {
            self.reset();
        } else {
            self.slots.clear();
            self.rail = None;
        }
    }

    pub fn reload(&mut self, next: &Config, old: &Config) {
        if let Some(popup) = &mut self.popup {
            popup.dirty |=
                next.theme != old.theme || next.font != old.font || next.mono != old.mono;
        }

        if next.dock != old.dock || next.icon_theme != old.icon_theme {
            self.reset();
            return;
        }

        let Some(rail) = &self.rail else { return };

        if self.drawer.is_some() && (next.iso != old.iso || next.theme != old.theme) {
            self.dirty[rail.widgets.len() + 1] = true;
        }

        let background = |theme: &stilra_ui::Theme| {
            (
                theme.shadow,
                theme.glass,
                theme.border,
                theme.highlight,
                theme.card,
                theme.separator,
            )
        };

        if background(&next.theme) != background(&old.theme)
            || next.font != old.font
            || next.mono != old.mono
        {
            self.dirty[0] = true;
            return;
        }

        for (index, widget) in rail.widgets.iter().enumerate() {
            self.dirty[index + 1] |= widget.colors(&old.theme) != widget.colors(&next.theme)
                || rail.pointer.hovered() == Some(index) && old.theme.hover != next.theme.hover
                || rail.focus.current() == Some(index) && old.theme.focus != next.theme.focus;
        }

        if old.clock12 != next.clock12 {
            self.invalidate_clock();
        }
    }

    pub fn release(&mut self, buffer: &WlBuffer) {
        if let Some(slot) = self.popup.as_mut().and_then(|popup| popup.slot.as_mut())
            && slot.buffer == *buffer
        {
            slot.busy = false;
            return;
        }

        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.buffer == *buffer) {
            slot.busy = false
        }
    }

    /// Repaints the dock widgets that show `app_id`.
    pub fn invalidate_dock(&mut self, app_id: &str) {
        let Some(rail) = &self.rail else { return };

        for (position, app) in rail.plan.apps.iter().enumerate() {
            if app.key == app_id
                && let Some(dirty) = self.dirty.get_mut(rail.dock_start() + position + 1)
            {
                *dirty = true;
            }
        }
    }

    /// Repaints the rail clock, and the calendar popup that shows the time too.
    pub fn invalidate_clock(&mut self) {
        if let Some(rail) = &self.rail {
            self.dirty[rail.widgets.len()] = true;
        }

        if self.detail == Some(crate::popup::Detail::Calendar)
            && let Some(popup) = &mut self.popup
        {
            popup.dirty = true;
        }
    }

    /// Pointer moved over rail widget `index`.
    pub fn hover_rail(&mut self, index: Option<usize>) {
        let Some(rail) = &mut self.rail else { return };
        let change = rail.pointer.hover(index);

        self.mark_rail(change);
    }

    /// Keyboard focus moved to rail widget `index`.
    pub fn focus_rail(&mut self, index: Option<usize>) {
        let Some(rail) = &mut self.rail else { return };
        let change = rail.focus.set(index);

        self.mark_rail(change);
    }

    /// Keyboard focus left the surface: no rail focus ring.
    pub fn lose_keyboard(&mut self) {
        let Some(rail) = &mut self.rail else { return };
        let change = rail.focus.sync(false);

        self.mark_rail(change);
    }

    fn mark_rail(&mut self, change: Option<Change>) {
        for index in change.into_iter().flat_map(Change::ids) {
            self.dirty[index + 1] = true;
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.popup.take();

        if let Some(role) = self.role.take() {
            role.destroy();
        }

        if let Some(surface) = self.surface.take() {
            surface.destroy();
        }

        if self.output.version() >= 3 {
            self.output.release();
        }
    }
}
