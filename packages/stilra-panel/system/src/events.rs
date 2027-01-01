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

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn empty_service_error_does_not_erase_a_pending_failure() {
    use std::os::fd::{AsFd, AsRawFd};
    use stilra_sys::event::{Poll, Timer};
    let bus = stilra_dbus::testing::TestBus::start()
        .expect("service test requires a private D-Bus daemon");
    let mut power = bus.peer();
    let serial = power.bus.request_name("org.freedesktop.UPower", 0).unwrap();
    power.reply(serial);

    let mut system =
        System::with_bus(Some(bus.peer().bus), &bus.sandbox().join("no-backlight")).unwrap();
    let poll = Poll::new().unwrap();
    let guard = Timer::registered(&poll, 2).unwrap();
    guard.set(3_000_000_000).unwrap();
    let fd = system.bus.as_ref().unwrap().as_fd();
    poll.watch(fd, 0).unwrap();
    poll.watch(power.bus.as_fd(), 1).unwrap();
    let fd = fd.as_raw_fd();
    let mut sent = 0;
    let mut received = 0;
    loop {
        match poll.wait().unwrap() {
            0 if sent == 0 => {
                system.dispatch(fd);
            }
            0 => {
                for mut msg in system.bus.as_mut().unwrap().poll_read().unwrap() {
                    if msg.error_name.as_deref() != Some("org.example.Denied") {
                        system.event(msg).unwrap();
                        continue;
                    }

                    // The second service error has no further diagnostic to consume.
                    if received == 1 {
                        msg.error_name = None;
                    }

                    assert_eq!(system.event(msg).unwrap(), Some(Change::Battery));
                    received += 1;
                    if received == 2 {
                        assert_eq!(system.take_error().as_deref(), Some("org.example.Denied"));
                        assert!(system.take_error().is_none());
                        return;
                    }
                }
            }
            1 => {
                for msg in power.bus.poll_read().unwrap() {
                    if msg.member.as_deref() == Some("GetAll") {
                        power
                            .bus
                            .send(msg.error("org.example.Denied", "access denied"))
                            .unwrap();
                        sent += 1;
                    }
                }
            }
            _ => panic!("expected two UPower replies, sent {sent}, received {received}"),
        }
    }
}
