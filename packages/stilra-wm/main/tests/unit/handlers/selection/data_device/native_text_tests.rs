//! The X bridge uses the same native clipboard owner as Wayland offers.
use std::sync::{Arc, Mutex};
use wayland_server::protocol::*;
use wayland_server::{Display, Resource};
use wm::testing::internals::user_data::Data;
use wm_selection::clipboard::source;
use wm_selection::data_control::focus::ClipboardData as _;
use wm_selection::data_control::{announce_controls, control_select};
use wm_selection::upkeep::DataDeviceState as _;
use wm_shell_model::selection::{ControlSource, Owner, Source};
use wm_state::State;
use wm_window_ops::lifecycle::LifecycleState as _;

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use wayland_server::backend::ObjectId;
use wayland_server::protocol::wl_data_source::WlDataSource;
use wm::testing::internals::xwayland::host::XwmState;
use wm_xwayland::XwmHost;

const TEXT: &[u8] = b"restored clipboard";

struct ControlText {
    object: WlDataSource,
    allowed: AtomicBool,
    mimes: Vec<String>,
    sent: Mutex<Vec<String>>,
}

impl ControlSource for ControlText {
    fn id(&self) -> ObjectId {
        self.object.id()
    }

    fn is_alive(&self) -> bool {
        self.object.is_alive()
    }

    fn authorized(&self) -> bool {
        self.allowed.load(Ordering::Relaxed)
    }

    fn mimes(&self) -> Vec<String> {
        self.mimes.clone()
    }

    fn send(&self, mime: &str, fd: OwnedFd) {
        self.sent.lock().unwrap().push(mime.to_owned());
        File::from(fd).write_all(TEXT).unwrap();
    }

    fn cancel(&self) {}
}

struct ClipboardCase {
    display: Display<State>,
    state: State,
    owner: Arc<ControlText>,
    _peers: [UnixStream; 2],
}

impl ClipboardCase {
    fn new(mimes: &[&str]) -> Self {
        let (harness, peer) = wm::testing::PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        let mut handle = display.handle();
        let (server, client_peer) = UnixStream::pair().unwrap();
        let origin = wm_capture_ops::policy::Origin::new(&server, &state.consent.policy);
        let client = handle.insert_client(server, Arc::new(origin)).unwrap();
        let object = client
            .create_resource::<WlDataSource, _, State>(
                &handle,
                3,
                wm_selection::Data(Mutex::new(Source::default())),
            )
            .unwrap();
        let owner = Arc::new(ControlText {
            object,
            allowed: AtomicBool::new(true),
            mimes: mimes.iter().map(|mime| (*mime).to_owned()).collect(),
            sent: Mutex::default(),
        });
        let surface = client
            .create_resource::<wl_surface::WlSurface, _, State>(&handle, 6, Data(()))
            .unwrap();
        state.new_surface(surface.clone());
        state.surfaces[0].x.window = Some(42);
        state.focused = Some(surface);
        control_select(&mut state, Some(owner.clone()));

        Self {
            display,
            state,
            owner,
            _peers: [peer, client_peer],
        }
    }

    fn send(&mut self) -> Option<Vec<u8>> {
        let (writer, mut reader) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        let sent = XwmState(&mut self.state).send_native_text(writer.into());
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        sent.then_some(bytes)
    }
}

#[stilra_unit::test]
fn control_text_is_announced_and_sent_to_the_focused_x_client() {
    let mut case = ClipboardCase::new(&["text/plain", "text/plain;charset=utf-8"]);
    assert!(XwmState(&mut case.state).has_native_text());
    assert!(XwmState(&mut case.state).take_native_changed());
    XwmState(&mut case.state).announce_native_text();
    assert!(XwmState(&mut case.state).take_native_changed());
    assert_eq!(case.send().as_deref(), Some(TEXT));
    assert_eq!(
        *case.owner.sent.lock().unwrap(),
        ["text/plain;charset=utf-8"]
    );
}

#[stilra_unit::test]
fn control_text_falls_back_to_plain_text() {
    let mut case = ClipboardCase::new(&["text/plain"]);
    assert_eq!(case.send().as_deref(), Some(TEXT));
    assert_eq!(*case.owner.sent.lock().unwrap(), ["text/plain"]);
}

#[stilra_unit::test]
fn revoked_or_destroyed_control_text_is_not_exported() {
    for destroyed in [false, true] {
        let mut case = ClipboardCase::new(&["text/plain"]);
        if destroyed {
            case.display
                .handle()
                .backend_handle()
                .destroy_object::<State>(&case.owner.id())
                .unwrap();
        } else {
            case.owner.allowed.store(false, Ordering::Relaxed);
        }

        XwmState(&mut case.state).take_native_changed();
        assert!(!XwmState(&mut case.state).has_native_text());
        XwmState(&mut case.state).announce_native_text();
        assert!(!XwmState(&mut case.state).take_native_changed());
        assert_eq!(case.send(), None);
        assert!(case.owner.sent.lock().unwrap().is_empty());
    }
}

#[stilra_unit::test]
fn native_text_requires_x_focus_before_sending() {
    let mut case = ClipboardCase::new(&["text/plain"]);
    case.state.focused = None;
    assert_eq!(case.send(), None);
    assert!(case.owner.sent.lock().unwrap().is_empty());
}

#[stilra_unit::test]
fn x_text_is_not_announced_or_sent_back_to_x() {
    let mut case = ClipboardCase::new(&["text/plain"]);
    State::set_x_text(&mut case.state, Some(Arc::from(TEXT)));
    XwmState(&mut case.state).take_native_changed();
    assert!(!XwmState(&mut case.state).has_native_text());
    XwmState(&mut case.state).announce_native_text();
    assert!(!XwmState(&mut case.state).take_native_changed());
    assert_eq!(case.send(), None);
    assert!(case.state.selection.clipboard.writes.is_empty());
}

#[stilra_unit::test]
fn ordinary_wayland_text_remains_available_to_x() {
    let mut case = ClipboardCase::new(&["text/plain"]);
    control_select(&mut case.state, None);
    source(&case.owner.object).lock().unwrap().mimes = vec!["text/plain".to_owned()];
    case.state
        .selection
        .clipboard
        .set_source(Some(case.owner.object.clone()));
    assert!(XwmState(&mut case.state).has_native_text());
    assert_eq!(
        case.state
            .selection
            .clipboard
            .native_text()
            .map(|(_, mime)| mime),
        Some("text/plain".to_owned())
    );
}

#[stilra_unit::test]
fn x_text_pending_writes_are_capped() {
    use std::os::fd::OwnedFd;
    use wm_selection::data_control::MAX_PENDING_WRITES;
    use wm_selection::data_control::OwnerData as _;

    let owner = Owner::XText(Arc::from(TEXT));
    let mut writes = Vec::new();
    for _ in 0..(MAX_PENDING_WRITES + 16) {
        let (write_end, _read_end) = UnixStream::pair().unwrap();
        owner.send("text/plain", OwnedFd::from(write_end), &mut writes);
    }
    assert_eq!(writes.len(), MAX_PENDING_WRITES);
}

#[stilra_unit::test]
fn data_control_receive_rejects_stale_and_locked_clipboard_and_primary_offers() {
    use std::os::fd::OwnedFd;
    use wm_selection::data_control::ControlOffer;

    let mut case = ClipboardCase::new(&["text/plain"]);
    let clip_gen = case.state.selection.clipboard.control_generation;
    let clip_offer = ControlOffer {
        owner: Owner::XText(Arc::from(TEXT)),
        generation: clip_gen,
        primary: false,
    };

    // Locked session rejects Receive even on current generation.
    case.state.session.lock.set_locked(true);
    let (w, _r) = UnixStream::pair().unwrap();
    clip_offer.receive(&mut case.state, "text/plain", OwnedFd::from(w));
    assert!(case.state.selection.clipboard.writes.is_empty());
    case.state.session.lock.set_locked(false);

    // Stale clipboard generation rejects Receive after announce_controls bumps it.
    announce_controls(&mut case.state);
    let (w, _r) = UnixStream::pair().unwrap();
    clip_offer.receive(&mut case.state, "text/plain", OwnedFd::from(w));
    assert!(case.state.selection.clipboard.writes.is_empty());

    // Current clipboard generation succeeds when unlocked.
    let fresh_clip = ControlOffer {
        owner: Owner::XText(Arc::from(TEXT)),
        generation: case.state.selection.clipboard.control_generation,
        primary: false,
    };
    let (w, _r) = UnixStream::pair().unwrap();
    fresh_clip.receive(&mut case.state, "text/plain", OwnedFd::from(w));
    assert_eq!(case.state.selection.clipboard.writes.len(), 1);
    case.state.selection.clipboard.writes.clear();

    // Primary lane: stale primary generation and locked state both reject Receive.
    let stale_primary = ControlOffer {
        owner: Owner::XText(Arc::from(TEXT)),
        generation: case.state.selection.clipboard.primary.control_generation,
        primary: true,
    };
    case.state.selection.clipboard.primary.control_generation = case
        .state
        .selection
        .clipboard
        .primary
        .control_generation
        .wrapping_add(1);
    let (w, _r) = UnixStream::pair().unwrap();
    stale_primary.receive(&mut case.state, "text/plain", OwnedFd::from(w));
    assert!(case.state.selection.clipboard.writes.is_empty());

    let fresh_primary = ControlOffer {
        owner: Owner::XText(Arc::from(TEXT)),
        generation: case.state.selection.clipboard.primary.control_generation,
        primary: true,
    };
    case.state.session.lock.set_locked(true);
    let (w, _r) = UnixStream::pair().unwrap();
    fresh_primary.receive(&mut case.state, "text/plain", OwnedFd::from(w));
    assert!(case.state.selection.clipboard.writes.is_empty());
}
