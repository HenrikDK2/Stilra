use stilra_input::tablet::{PEN_BUTTONS, TabletFrame, ToolKind};
use wayland_protocols::wp::tablet::zv2::server::{
    zwp_tablet_seat_v2 as seat, zwp_tablet_tool_v2 as tool_v2, zwp_tablet_v2 as tablet,
};
use wayland_server::{Client, Resource, protocol::wl_surface};

pub struct Tool {
    pub tablet: tablet::ZwpTabletV2,
    pub object: tool_v2::ZwpTabletToolV2,
    pub focus: Option<wl_surface::WlSurface>,
    kind: ToolKind,
    other: Vec<(ToolKind, tool_v2::ZwpTabletToolV2)>,
    pressure: bool,
    down: bool,
    buttons: u8,
}

impl Tool {
    /// The tool just announced as `object`, a pen of `tablet`.
    #[inline]
    pub fn new(
        tablet: tablet::ZwpTabletV2,
        object: tool_v2::ZwpTabletToolV2,
        pressure: bool,
    ) -> Self {
        Self {
            tablet,
            object,
            focus: None,
            kind: ToolKind::Pen,
            other: Vec::new(),
            pressure,
            down: false,
            buttons: 0,
        }
    }

    #[inline]
    pub fn select(
        &mut self,
        kind: ToolKind,
        seat: &seat::ZwpTabletSeatV2,
        serial: u32,
        time: u32,
        announce: impl FnOnce(&Client, ToolKind, bool) -> Option<tool_v2::ZwpTabletToolV2>,
    ) -> bool {
        if self.kind == kind && self.object.is_alive() {
            return true;
        }

        self.leave(serial, time);
        self.other.retain(|(_, object)| object.is_alive());

        let next = if let Some(index) = self.other.iter().position(|(old, _)| *old == kind) {
            self.other.swap_remove(index).1
        } else {
            let Some(object) = seat
                .client()
                .and_then(|client| announce(&client, kind, self.pressure))
            else {
                return false;
            };
            object
        };
        let old = std::mem::replace(&mut self.object, next);

        if old.is_alive() {
            self.other.push((self.kind, old));
        }

        self.kind = kind;
        true
    }

    #[inline]
    pub fn remove(&mut self, serial: u32, time: u32) {
        self.leave(serial, time);
        self.object.removed();

        for (_, object) in self.other.drain(..) {
            object.removed();
        }

        self.tablet.removed();
    }

    #[inline]
    pub fn owns(&self, surface: &wl_surface::WlSurface) -> bool {
        self.tablet.is_alive()
            && self.object.is_alive()
            && self.object.id().same_client_as(&surface.id())
    }

    #[inline]
    pub fn grab(&self) -> Option<&wl_surface::WlSurface> {
        self.focus
            .as_ref()
            .filter(|surface| surface.is_alive() && (self.down || self.buttons != 0))
    }

    #[inline]
    pub fn leave(&mut self, serial: u32, time: u32) {
        if self.focus.take().is_none() {
            return;
        }

        self.change_tip(serial, false);
        self.change_buttons(serial, 0);
        self.object.proximity_out();
        self.object.frame(time);
    }

    #[inline]
    pub fn update(
        &mut self,
        serial: u32,
        time: u32,
        frame: TabletFrame,
        place: Option<(wl_surface::WlSurface, (f64, f64))>,
    ) {
        if self.focus.as_ref() != place.as_ref().map(|(surface, _)| surface) {
            self.leave(serial, time);
        }

        let Some((surface, (x, y))) = place else {
            return;
        };

        if self.focus.is_none() {
            self.object.proximity_in(serial, &self.tablet, &surface);
            self.focus = Some(surface);
        }

        self.object.motion(x, y);

        if let Some(pressure) = frame.pressure
            && !matches!(self.kind, ToolKind::Mouse | ToolKind::Lens)
        {
            self.object.pressure(pressure);
        }

        self.change_tip(serial, frame.down);
        self.change_buttons(serial, frame.buttons);
        self.object.frame(time);
    }

    fn change_tip(&mut self, serial: u32, down: bool) {
        match (self.down, down) {
            (false, true) => self.object.down(serial),
            (true, false) => self.object.up(),
            _ => {}
        }

        self.down = down;
    }

    fn change_buttons(&mut self, serial: u32, buttons: u8) {
        for (index, code) in PEN_BUTTONS.into_iter().enumerate() {
            let mask = 1 << index;

            if (self.buttons ^ buttons) & mask == 0 {
                continue;
            }

            let state = if buttons & mask == 0 {
                tool_v2::ButtonState::Released
            } else {
                tool_v2::ButtonState::Pressed
            };
            self.object.button(serial, u32::from(code), state);
        }

        self.buttons = buttons;
    }
}
