use super::{tablet, tool_v2, *};
use stilra_input::tablet::{PEN_BUTTONS, TabletFrame};

pub(super) struct Tool {
    pub tablet: tablet::ZwpTabletV2,
    pub object: tool_v2::ZwpTabletToolV2,
    pub focus: Option<wl_surface::WlSurface>,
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
            .create_resource::<tablet::ZwpTabletV2, _, State>(display, version, ())
            .ok()?;
        let object = client
            .create_resource::<tool_v2::ZwpTabletToolV2, _, State>(display, version, ())
            .ok()?;
        seat.tablet_added(&tablet);
        tablet.name(name.to_owned());
        tablet.done();
        seat.tool_added(&object);
        object._type(tool_v2::Type::Pen);

        if pressure {
            object.capability(tool_v2::Capability::Pressure);
        }

        object.done();

        Some(Self {
            tablet,
            object,
            focus: None,
            down: false,
            buttons: 0,
        })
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

        if let Some(pressure) = frame.pressure {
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
