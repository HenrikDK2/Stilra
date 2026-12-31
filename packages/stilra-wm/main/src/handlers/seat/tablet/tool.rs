use super::{tablet, tool_v2, *};
use stilra_input::tablet::{PEN_BUTTONS, TabletFrame, ToolKind};

pub(super) struct Tool {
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
    pub fn announce(
        seat: &seat::ZwpTabletSeatV2,
        client: &Client,
        display: &DisplayHandle,
        name: &str,
        pressure: bool,
    ) -> Option<Self> {
        let version = seat.version();
        let tablet = client
            .create_resource::<tablet::ZwpTabletV2, _, State>(display, version, Data(()))
            .ok()?;
        seat.tablet_added(&tablet);
        tablet.name(name.to_owned());
        tablet.done();
        let kind = ToolKind::Pen;
        let object = Self::announce_kind(seat, client, display, kind, pressure)?;

        Some(Self {
            tablet,
            object,
            focus: None,
            kind,
            other: Vec::new(),
            pressure,
            down: false,
            buttons: 0,
        })
    }

    fn announce_kind(
        seat: &seat::ZwpTabletSeatV2,
        client: &Client,
        display: &DisplayHandle,
        kind: ToolKind,
        pressure: bool,
    ) -> Option<tool_v2::ZwpTabletToolV2> {
        let object = client
            .create_resource::<tool_v2::ZwpTabletToolV2, _, State>(
                display,
                seat.version(),
                Data(()),
            )
            .ok()?;
        seat.tool_added(&object);
        object._type(match kind {
            ToolKind::Pen => tool_v2::Type::Pen,
            ToolKind::Eraser => tool_v2::Type::Eraser,
            ToolKind::Airbrush => tool_v2::Type::Airbrush,
            ToolKind::Mouse => tool_v2::Type::Mouse,
            ToolKind::Lens => tool_v2::Type::Lens,
        });

        if pressure && !matches!(kind, ToolKind::Mouse | ToolKind::Lens) {
            object.capability(tool_v2::Capability::Pressure);
        }

        object.done();
        Some(object)
    }

    pub fn select(
        &mut self,
        kind: ToolKind,
        seat: &seat::ZwpTabletSeatV2,
        display: &DisplayHandle,
        serial: u32,
        time: u32,
    ) -> bool {
        if self.kind == kind && self.object.is_alive() {
            return true;
        }

        self.leave(serial, time);
        self.other.retain(|(_, object)| object.is_alive());

        let next = if let Some(index) = self.other.iter().position(|(old, _)| *old == kind) {
            self.other.swap_remove(index).1
        } else {
            let Some(object) = seat.client().and_then(|client| {
                Self::announce_kind(seat, &client, display, kind, self.pressure)
            }) else {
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

    pub fn remove(&mut self, serial: u32, time: u32) {
        self.leave(serial, time);
        self.object.removed();

        for (_, object) in self.other.drain(..) {
            object.removed();
        }

        self.tablet.removed();
    }

    pub fn owns(&self, surface: &wl_surface::WlSurface) -> bool {
        self.tablet.is_alive()
            && self.object.is_alive()
            && self.object.id().same_client_as(&surface.id())
    }

    pub fn grab(&self) -> Option<&wl_surface::WlSurface> {
        self.focus
            .as_ref()
            .filter(|surface| surface.is_alive() && (self.down || self.buttons != 0))
    }

    pub fn leave(&mut self, serial: u32, time: u32) {
        if self.focus.take().is_none() {
            return;
        }

        self.change_tip(serial, false);
        self.change_buttons(serial, 0);
        self.object.proximity_out();
        self.object.frame(time);
    }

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
