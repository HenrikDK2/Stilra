//! A monitor plugged in while the session is locked, with a lock client that draws nothing: from
//! its first frame it shows the plain background, never the window that waits there.

use std::time::Duration;
use stilra_journey::testing::{Control, Fixture, Frame, Input, Options};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, delegate_noop, protocol::wl_registry,
};
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1 as Manager,
    ext_session_lock_v1::ExtSessionLockV1 as Lock,
};

const FRAME: Duration = Duration::from_millis(9);
const SIZE: (i32, i32) = (640, 400);
const SECRET: u32 = 0xd0_30_a0;
const SECRET_RGB: [u8; 3] = [0xd0, 0x30, 0xa0];

/// Asks for the lock as soon as it can and never makes a lock surface.
#[derive(Default)]
struct Locker {
    lock: Option<Lock>,
}

delegate_noop!(Locker: ignore Manager);
delegate_noop!(Locker: ignore Lock);

impl Dispatch<wl_registry::WlRegistry, ()> for Locker {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
            && interface == "ext_session_lock_manager_v1"
        {
            let manager: Manager = registry.bind(name, 1, queue, ());
            state.lock = Some(manager.lock(queue, ()));
        }
    }
}

fn lock(wm: &mut Fixture) -> (Connection, EventQueue<Locker>, Locker) {
    let connection = Connection::from_socket(wm.connect_external()).expect("connect");
    let mut queue = connection.new_event_queue();
    connection.display().get_registry(&queue.handle(), ());
    let mut locker = Locker::default();
    connection.flush().expect("ask for the globals");
    wm.advance(FRAME);
    let read = connection
        .prepare_read()
        .expect("no events before the globals");
    read.read().expect("read the globals");
    queue.dispatch_pending(&mut locker).expect("the globals");
    assert!(locker.lock.is_some(), "the lock is offered");
    connection.flush().expect("ask for the lock");
    wm.advance(FRAME);

    (connection, queue, locker)
}

fn configure(wm: &mut Fixture, second: &str) {
    let path = Fixture::config_path();
    std::fs::create_dir_all(path.parent().expect("config folder")).expect("config folder");
    let text =
        format!("animations {{\n enabled = no\n}}\noutput WM-2 {{\n enabled = {second}\n}}\n");
    std::fs::write(path, text).expect("write the config");
    assert_eq!(wm.reload_config(), Vec::<String>::new());
}

/// Every pixel of the monitor in `column` has the same colour.
fn plain(frame: &Frame, column: usize) -> bool {
    let (width, height) = (SIZE.0 as usize, SIZE.1 as usize);
    let left = column * width;
    let first = frame.rgb(left, 0);
    (0..height).all(|y| (left..left + width).all(|x| frame.rgb(x, y) == first))
}

#[test]
fn a_monitor_plugged_in_while_locked_shows_only_the_background() {
    let mut wm = Fixture::with_options(Options {
        size: SIZE,
        outputs: 2,
        ..Options::default()
    });
    configure(&mut wm, "yes");
    // The focus follows the pointer to WM-2.
    let (x, y) = (f64::from(SIZE.0 * 3 / 2), f64::from(SIZE.1 / 2));
    wm.input(Input::PointerTo { x, y });
    let client = wm.add_client();
    wm.client(client).create_window("secret", SECRET);
    wm.advance(FRAME);
    let secret = |frame: &Frame| frame.rgb(SIZE.0 as usize * 3 / 2, SIZE.1 as usize / 2);
    assert_eq!(secret(&wm.frame()), SECRET_RGB, "the window is on WM-2");
    configure(&mut wm, "no");

    let _locker = lock(&mut wm);
    assert!(plain(&wm.frame(), 0), "locked");

    configure(&mut wm, "yes");
    let mut frames = 0;
    wm.advance(Duration::ZERO);
    for _ in 0..20 {
        let frame = wm.frame();
        if frame.width == 2 * SIZE.0 as usize {
            assert!(plain(&frame, 0) && plain(&frame, 1), "frame {frames}");
            frames += 1;
        }
        wm.advance(FRAME);
    }
    assert!(frames > 15, "WM-2 is back: {frames} frames");
}
