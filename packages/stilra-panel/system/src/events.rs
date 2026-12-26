use crate::{Change, System, brightness};
use std::io;
use stilra_dbus::{Kind, Message, Service};
use stilra_login::SessionEvent;

impl System {
    /// Apply one bus message and report which service snapshot changed.
    pub(super) fn event(&mut self, mut msg: Message) -> io::Result<Option<Change>> {
        if let (Some(network), Some(bus)) = (&mut self.network, &mut self.bus)
            && network.on_message(bus, &mut msg)?
        {
            if msg.kind == Kind::Error
                && let Some(error) = network.take_error()
            {
                self.last_error = Some(error);
            }

            self.alerts.observe(network.link_events());
            self.resume_vpn();

            return Ok(Some(Change::Network));
        }

        if let (Some(bluetooth), Some(bus)) = (&mut self.bluetooth, &mut self.bus)
            && bluetooth.dispatch(bus, &mut msg)?
        {
            if msg.kind == Kind::Error
                && let Some(error) = bluetooth.take_error()
            {
                self.last_error = Some(error);
            }

            return Ok(Some(Change::Bluetooth));
        }

        if let (Some(battery), Some(bus)) = (&mut self.battery, &mut self.bus)
            && battery.on_message(bus, &mut msg)?
        {
            if msg.kind == Kind::Error
                && let Some(error) = battery.take_error()
            {
                self.last_error = Some(error);
            }

            return Ok(Some(Change::Battery));
        }

        if let (Some(session), Some(bus)) = (&mut self.session, &mut self.bus)
            && let Some(event) = session.on_message(bus, &mut msg)?
        {
            if msg.kind == Kind::Error
                && let Some(error) = session.take_error()
            {
                self.last_error = Some(error);
            }

            match event {
                SessionEvent::SessionChanged => {
                    self.backlight = brightness::discover(&self.backlights);
                    self.backlight_key = self.backlight_key.wrapping_add(1).max(1);
                }
                SessionEvent::BrightnessSet | SessionEvent::BrightnessFailed => {
                    if !session.brightness_pending()
                        && let Some(light) = &mut self.backlight
                    {
                        light.reconciled();
                    }
                    if let Err(error) = self.refresh_brightness() {
                        self.backlight = None;
                        self.last_error = Some(error.to_string());
                    }
                }
                _ => {}
            }

            return Ok(Some(Change::Brightness));
        }

        if msg.kind == Kind::Call
            && let (Some(bluetooth), Some(bus)) = (&mut self.bluetooth, &mut self.bus)
            && bluetooth.dispatch_agent_call(bus, &msg)?
        {
            return Ok(Some(Change::Bluetooth));
        }

        Ok(None)
    }
}
