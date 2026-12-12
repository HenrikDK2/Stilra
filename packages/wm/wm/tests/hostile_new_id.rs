//! Hostile clients: a request that creates an object on a path the compositor refuses must
//! still get that object, inert, instead of crashing the compositor.
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::time::Duration;

use stilra_panel_protocol::panel::wm_panel_v1::WmPanelV1;
use stilra_share_protocol::client::wm_share_session_v1::{self, WmShareSessionV1};
use stilra_test::{KillOnDrop, Sandbox, Watchdog};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_compositor::WlCompositor, wl_registry::WlRegistry, wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
};

use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_keyboard_grab_v2::ZwpInputMethodKeyboardGrabV2 as Grab,
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2 as Manager,
    zwp_input_method_v2::{self as method, ZwpInputMethodV2 as Method},
    zwp_input_popup_surface_v2::ZwpInputPopupSurfaceV2 as Popup,
};

/// A headless compositor without companions, so no client is the launched panel.
struct Compositor {
    // Field order: the compositor dies before its runtime directory is removed.
    process: KillOnDrop,
    sandbox: Sandbox,
}

impl Compositor {
    fn start(label: &str) -> Self {
        let sandbox = Sandbox::new(label);
        let mut command = Command::new(env!("CARGO_BIN_EXE_wm"));
        sandbox.apply_xdg(&mut command);
        if label.starts_with("hostile-ime-") {
            let config = sandbox.join("ime-config");
            let path = std::env::current_exe().unwrap();
            std::fs::write(
                &config,
                format!("app {} {{\n input-method = allow\n}}\n", path.display()),
            )
            .unwrap();
            command.arg("--config").arg(config);
        }
        command
            .args([
                "--backend",
                "headless",
                "--socket",
                "wm-test",
                "--size",
                "320x240",
            ])
            .env("WM_TEST_COMPANIONS", "off")
            .env("WM_TEST_ANIMATIONS", "off")
            .env("WM_TEST_IDLE", "off")
            .env("WM_PORTAL", "")
            .env("VK_LOADER_DRIVERS_SELECT", "lvp_icd*")
            .env("VK_LOADER_LAYERS_DISABLE", "*")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DEBUG");
        let (process, line) = KillOnDrop::spawn_ready(&mut command).unwrap();
        assert_eq!(line, "wm-test", "compositor did not report its socket");

        Self { process, sandbox }
    }

    fn connect(&self) -> Connection {
        let stream = UnixStream::connect(self.sandbox.join("runtime/wm-test")).unwrap();

        Connection::from_socket(stream).unwrap()
    }

    /// Fails with the exit status if the compositor is gone.
    fn assert_alive(&mut self) {
        let status = self.process.try_wait().unwrap();
        assert!(status.is_none(), "compositor exited: {status:?}");
    }
}

#[derive(Default)]
struct Probe {
    stopped: Vec<u32>,
    unavailable: usize,
}

impl Dispatch<WlRegistry, GlobalListContents> for Probe {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Probe: ignore WmPanelV1);

impl Dispatch<WmShareSessionV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &WmShareSessionV1,
        event: wm_share_session_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wm_share_session_v1::Event::Stopped {
            reason: wayland_client::WEnum::Value(reason),
        } = event
        {
            state.stopped.push(reason.into());
        }
    }
}

delegate_noop!(Probe: ignore WlSeat);
delegate_noop!(Probe: ignore WlSurface);
delegate_noop!(Probe: WlCompositor);
delegate_noop!(Probe: Manager);
delegate_noop!(Probe: ignore Grab);
delegate_noop!(Probe: ignore Popup);

impl Dispatch<Method, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &Method,
        event: method::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let method::Event::Unavailable = event {
            state.unavailable += 1;
        }
    }
}

/// Binds the input method manager and returns the second input method of this connection,
/// which the compositor refuses with `unavailable` since the first is live.
fn refused_method(
    connection: &Connection,
) -> (
    wayland_client::globals::GlobalList,
    EventQueue<Probe>,
    Probe,
    Method,
) {
    let (globals, mut queue) = registry_queue_init::<Probe>(connection).unwrap();
    let handle = queue.handle();
    let seat: WlSeat = globals.bind(&handle, 1..=5, ()).unwrap();
    let manager: Manager = globals.bind(&handle, 1..=1, ()).unwrap();
    let mut probe = Probe::default();
    let _first = manager.get_input_method(&seat, &handle, ());
    let second = manager.get_input_method(&seat, &handle, ());
    queue.roundtrip(&mut probe).unwrap();
    assert_eq!(probe.unavailable, 1, "second input method was not refused");

    (globals, queue, probe, second)
}

/// A refused input method asks for a keyboard grab: the grab must exist, inert.
#[test]
fn refused_input_method_keyboard_grab_is_inert() {
    let _watchdog = Watchdog::start("refused_input_method_grab", Duration::from_secs(60));
    let mut compositor = Compositor::start("hostile-ime-grab");
    let connection = compositor.connect();
    let (_globals, mut queue, mut probe, refused) = refused_method(&connection);

    let grab = refused.grab_keyboard(&queue.handle(), ());
    let synced = queue.roundtrip(&mut probe);

    compositor.assert_alive();
    synced.expect("connection lost after a refused input method grabbed the keyboard");
    grab.release();
    queue.roundtrip(&mut probe).unwrap();
    compositor.assert_alive();
}

/// A refused input method asks for a popup surface: the popup must exist, inert.
#[test]
fn refused_input_method_popup_is_inert() {
    let _watchdog = Watchdog::start("refused_input_method_popup", Duration::from_secs(60));
    let mut compositor = Compositor::start("hostile-ime-popup");
    let connection = compositor.connect();
    let (globals, mut queue, mut probe, refused) = refused_method(&connection);
    let handle = queue.handle();
    let wl_compositor: WlCompositor = globals.bind(&handle, 1..=4, ()).unwrap();
    let surface = wl_compositor.create_surface(&handle, ());

    let popup = refused.get_input_popup_surface(&surface, &handle, ());
    let synced = queue.roundtrip(&mut probe);

    compositor.assert_alive();
    synced.expect("connection lost after a refused input method asked for a popup");
    popup.destroy();
    queue.roundtrip(&mut probe).unwrap();
    compositor.assert_alive();
}

/// An unsandboxed client that is not the launched panel asks for a window preview: the session
/// it names must exist and stop at once, and the compositor must survive.
#[test]
fn untrusted_panel_preview_gets_a_stopped_session() {
    let _watchdog = Watchdog::start("untrusted_panel_preview", Duration::from_secs(60));
    let mut compositor = Compositor::start("hostile-preview");
    let connection = compositor.connect();
    let (globals, mut queue) = registry_queue_init::<Probe>(&connection).unwrap();
    let handle = queue.handle();
    let panel: WmPanelV1 = globals.bind(&handle, 10..=13, ()).unwrap();
    let mut probe = Probe::default();

    let session = panel.preview(0, 160, 100, &handle, ());
    let synced = queue.roundtrip(&mut probe);

    compositor.assert_alive();
    synced.expect("connection lost after an untrusted preview");
    assert_eq!(
        probe.stopped.len(),
        1,
        "session was not stopped: {:?}",
        probe.stopped
    );

    // The connection stays usable: stopping the inert session is an ordinary request.
    session.stop(wm_share_session_v1::Reason::Client);
    queue.roundtrip(&mut probe).unwrap();
    compositor.assert_alive();
}
