#[path = "services/fake.rs"]
mod fake;
#[path = "services/wire.rs"]
mod wire;
use panel_system::{System, brightness::Brightness};
use std::{
    fs,
    os::fd::{AsFd, AsRawFd},
    path::PathBuf,
    time::{Duration, Instant},
};

use stilra_dbus::testing::{FixtureObjects, TestBus};
use stilra_dbus::{Connection, Message, Type, Value};

use stilra_sys::event::{Poll, Timer};

struct Flow {
    poll: Poll,
    timer: Timer,
    bus: TestBus,
    peers: [Option<Connection>; 4],
    objects: [FixtureObjects; 4],
    system: System,
    backlight: PathBuf,
    calls: Vec<String>,
    dispatch_time: Duration,
}

impl Flow {
    fn start() -> Self {
        let bus = TestBus::start().expect("private dbus-daemon");
        let root = bus.sandbox().join("lights");
        let device = root.join("panel");
        fs::create_dir_all(&device).unwrap();
        fs::write(device.join("max_brightness"), "8").unwrap();
        let backlight = device.join("brightness");
        fs::write(&backlight, "4").unwrap();
        let poll = Poll::new().unwrap();
        let timer = Timer::new().unwrap();
        timer.set(3_000_000_000).unwrap();
        poll.watch(timer.as_fd(), 9).unwrap();
        let system =
            System::with_bus(Some(Connection::connect(bus.address()).unwrap()), &root).unwrap();
        poll.watch(system.fds().next().unwrap().fd, 4).unwrap();
        let mut flow = Self {
            poll,
            timer,
            bus,
            peers: Default::default(),
            objects: std::array::from_fn(fake::objects),
            system,
            backlight,
            calls: Vec::new(),
            dispatch_time: Duration::ZERO,
        };

        for i in 0..4 {
            flow.appear(i);
        }

        flow
    }

    fn appear(&mut self, i: usize) {
        self.objects[i] = fake::objects(i);
        let mut peer = self.bus.peer();
        let serial = peer.bus.request_name(fake::NAMES[i], 0).unwrap();
        peer.reply(serial);
        self.poll.watch(peer.bus.as_fd(), i as u64).unwrap();
        self.peers[i] = Some(peer.bus);
    }

    fn emit(&mut self, index: usize, update: impl FnOnce(&mut FixtureObjects) -> Message) {
        let signal = update(&mut self.objects[index]);
        self.peers[index].as_mut().unwrap().send(signal).unwrap();
    }

    fn step(&mut self) {
        let interest = self.system.fds().next().expect("system bus");
        let fd = interest.fd;
        self.poll
            .interest(fd, 4, interest.readable, interest.writable)
            .unwrap();
        let fd = fd.as_raw_fd();

        for (i, p) in self.peers.iter().enumerate() {
            if let Some(peer) = p {
                self.poll
                    .interest(peer.as_fd(), i as u64, true, peer.wants_write())
                    .unwrap();
            }
        }

        match self.poll.wait().unwrap() {
            4 => {
                let start = Instant::now();
                self.system.dispatch(fd);
                self.dispatch_time += start.elapsed();
                assert_eq!(self.system.take_error(), None);
            }
            9 => panic!("flow timed out"),
            i => {
                let peer = self.peers[i as usize].as_mut().unwrap();
                peer.flush().unwrap();

                for msg in peer.poll_read().unwrap() {
                    if msg.kind == stilra_dbus::Kind::Call {
                        self.calls.push(msg.member.clone().unwrap());
                    }

                    for reply in fake::respond(
                        i as usize,
                        &mut self.objects[i as usize],
                        msg,
                        &self.backlight,
                    ) {
                        peer.send(reply).unwrap();
                    }
                }
            }
        }
    }

    fn until(&mut self, predicate: impl Fn(&Flow) -> bool) {
        while !predicate(self) {
            self.step();
        }
    }
}

#[test]
fn service_controls_and_recovery() {
    let mut flow = Flow::start();
    flow.until(|f| {
        f.system.network().is_some_and(|n| n.vpns().count() == 1)
            && f.system.bluetooth().is_some()
            && f.system.battery().is_some()
            && f.system.brightness(false) == Brightness::Percent(50)
    });
    let network = flow.system.network().unwrap();
    assert_eq!(network.ethernet_connected, Some(true));
    let link = network.ethernet().unwrap();
    assert_eq!(link.interface, "enp3s0");
    assert_eq!(link.speed, Some(2500));
    assert_eq!(link.mac, Some("52:54:00:12:34:56"));
    assert_eq!(link.address.as_deref(), Some("192.168.1.20/24"));
    assert_eq!(link.gateway, Some("192.168.1.1"));
    assert_eq!(link.dns, ["1.1.1.1"]);
    assert_eq!(
        network.active_wifi().unwrap().ssid().collect::<Vec<_>>(),
        b"A"
    );
    assert_eq!(network.access_points().next().unwrap().strength, 88);
    assert_eq!(network.vpns().next().unwrap().name, "office");
    assert_eq!(
        flow.system
            .bluetooth()
            .unwrap()
            .connected_devices()
            .collect::<Vec<_>>(),
        ["Headset"]
    );
    let battery = flow.system.battery().unwrap();
    assert!(battery.low && !battery.charging);
    assert_eq!(battery.time_to_empty, Some(90));
    assert_eq!(flow.system.brightness(true), Brightness::Unsupported);
    flow.system.request_scan().unwrap();
    flow.system.connect("/ap").unwrap();
    flow.system.toggle_vpn("/vpn").unwrap();
    flow.system.toggle_wifi().unwrap();
    flow.system.toggle_bluetooth().unwrap();
    flow.system.set_brightness(75).unwrap();
    flow.until(|f| {
        !f.system.network().unwrap().wifi_enabled
            && !f.system.bluetooth().unwrap().powered
            && f.system.brightness(false) == Brightness::Percent(75)
    });

    for command in [
        "RequestScan",
        "AddAndActivateConnection",
        "ActivateConnection",
    ] {
        assert!(flow.calls.iter().any(|name| name == command));
    }
    flow.until(|f| f.system.network().unwrap().vpns().next().unwrap().active == Some("/active"));
    flow.system.toggle_vpn("/vpn").unwrap();
    flow.emit(0, |objects| objects.add("/saved", fake::PROFILE, []));
    flow.until(|f| {
        let network = f.system.network().unwrap();
        network.saved_profile(&network.active_wifi().unwrap()) == Some("/saved")
    });
    flow.system.connect("/ap").unwrap();
    flow.until(|f| {
        f.calls
            .iter()
            .filter(|name| name.as_str() == "ActivateConnection")
            .count()
            == 2
    });
    assert!(flow.calls.iter().any(|name| name == "DeactivateConnection"));

    hotplug(&mut flow);
    flow.peers = Default::default();
    flow.until(|f| {
        f.system.network().is_none()
            && f.system.battery().is_none()
            && f.system.bluetooth().is_none()
            && f.system.brightness(false) == Brightness::Unavailable
    });

    for i in 0..4 {
        flow.appear(i);
    }

    recovery(flow);
}

/// Wireless devices and battery type come and go while the services stay.
fn hotplug(flow: &mut Flow) {
    // Wireless device hotplug: only a wired device left, then wifi returns.
    assert!(flow.system.network().unwrap().has_wifi_device);
    flow.emit(0, |objects| objects.remove("/wifi", fake::WIFI).unwrap());
    flow.until(|f| !f.system.network().unwrap().has_wifi_device);
    assert_eq!(
        flow.system.network().unwrap().ethernet_connected,
        Some(true)
    );
    flow.emit(0, |objects| {
        objects.add(
            "/wifi",
            fake::WIFI,
            [("AccessPoints", Value::Array(Type::Basic('o'), vec![]))],
        )
    });
    flow.until(|f| f.system.network().unwrap().has_wifi_device);

    // Drop an invalidated value until the peer answers the new GetAll.
    flow.emit(2, |_| {
        Message::signal(
            fake::DISPLAY,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            vec![
                wire::string(fake::BATTERY),
                Value::dict_sv([]),
                wire::strings(&["Percentage"]),
            ],
        )
    });
    flow.until(|f| f.system.battery().is_none());
    flow.until(|f| f.system.battery().is_some());

    // A non-battery aggregate device hides the battery.
    flow.emit(2, |objects| {
        objects
            .set(fake::DISPLAY, fake::BATTERY, "Type", Value::U32(1))
            .unwrap()
    });
    flow.until(|f| f.system.battery().is_none());
    flow.emit(2, |objects| {
        objects
            .set(fake::DISPLAY, fake::BATTERY, "Type", Value::U32(2))
            .unwrap()
    });
    flow.until(|f| f.system.battery().is_some());
}

/// Every service is back: state resyncs, then signals stream cheaply.
fn recovery(mut flow: Flow) {
    flow.until(|f| {
        f.system.network().is_some_and(|n| n.vpns().count() == 1)
            && f.system.battery().is_some()
            && f.system.bluetooth().is_some()
            && f.system.brightness(false) == Brightness::Percent(75)
    });
    flow.dispatch_time = Duration::ZERO;

    for percent in 1..=100 {
        flow.emit(2, |objects| {
            objects
                .set(
                    fake::DISPLAY,
                    fake::BATTERY,
                    "Percentage",
                    Value::Double(percent.into()),
                )
                .unwrap()
        });
        flow.until(|f| f.system.battery().unwrap().percent == f64::from(percent));
    }

    eprintln!(
        "dispatch {:.3} us/signal",
        flow.dispatch_time.as_secs_f64() * 10_000.
    );

    if std::env::var_os("PANEL_MEASURE_IDLE").is_some() {
        flow.timer.set(1_000_000_000).unwrap();
        assert_eq!(flow.poll.wait().unwrap(), 9);
        eprintln!("idle wakeups 0 in 1 s");
    }
}
