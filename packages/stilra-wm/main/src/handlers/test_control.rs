//! Tier-2 journey control (`stilra_test_control_v1`), compiled only with the `testing` feature.
//!
//! Gating, both required: the build has the feature, and the compositor starts with
//! `STILRA_TEST_CONTROL_SECRET` naming a file that holds the run's secret (at least 32
//! characters). `advance_clock` needs the session's virtual clock page
//! (`STILRA_VCLOCK`). The file is read once at startup and unlinked; without it no global exists.
//! The global is hidden from security-context (sandboxed) clients, and a bound object answers
//! nothing but `authenticate` until the secret matched; a wrong secret is a protocol error that
//! disconnects the client.

use crate::handlers::shell::foreign_toplevel::requests::ForeignRequestState as _;
use crate::input::FocusStateApi as _;
use crate::input::ownership::OwnershipStateApi as _;
use crate::input::pointer::PointerEventStateApi as _;
use crate::input::pointer::space::PointerSpaceState as _;
use crate::render::gpu::dump::GpuDumpState;
use crate::state::State;
use crate::user_data::Data;
use ::wayland_server;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use wayland_server::Client;
use wayland_server::DataInit;
use wayland_server::Dispatch;
use wayland_server::DisplayHandle;
use wayland_server::GlobalDispatch;
use wayland_server::New;
use wayland_server::Resource;
use wayland_server::protocol::wl_pointer::ButtonState;

use stilra_protocols::server::test_control::*;
use stilra_test_control_v1::Error;
use stilra_test_control_v1::Request;
use stilra_test_control_v1::StilraTestControlV1;

mod windows;

pub const SECRET_VARIABLE: &str = "STILRA_TEST_CONTROL_SECRET";
const MIN_SECRET: usize = 32;

/// Per-object state: whether this client presented the secret.
#[derive(Default)]
pub struct Session {
    authenticated: AtomicBool,
}

struct Control {
    secret: Vec<u8>,
    clients: Vec<StilraTestControlV1>,
    windows: windows::Watch,
    /// Clients owed `clock_advanced`: sent once no timer of this process is due.
    clock_acks: Vec<StilraTestControlV1>,
    /// Whether the initial frame is drawn. Clients are served early, before it exists.
    drawn: bool,
    /// `capture_frame` requests that arrived before the initial frame, answered with it.
    early_captures: Vec<StilraTestControlV1>,
    /// Captures that met a frame of another size (a resize cleared it); retried after
    /// each draw with the passes they have waited.
    resized_captures: Vec<(StilraTestControlV1, u32)>,
}

static CONTROL: Mutex<Option<Control>> = Mutex::new(None);

fn control() -> std::sync::MutexGuard<'static, Option<Control>> {
    CONTROL.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Create the global when the run's secret file is present; consume the file.
pub fn register(display: &DisplayHandle) {
    let Some(path) = std::env::var_os(SECRET_VARIABLE) else {
        return;
    };

    let secret = match std::fs::read(&path) {
        Ok(bytes) => bytes.trim_ascii().to_vec(),
        Err(error) => {
            stilra_log::warn!(
                "test-control",
                "secret unreadable, control disabled: {error}"
            );
            return;
        }
    };

    // Unlink first: the path then leads nowhere for any later process of the session.
    let _ = std::fs::remove_file(&path);

    if secret.len() < MIN_SECRET {
        stilra_log::warn!(
            "test-control",
            "secret shorter than {MIN_SECRET} bytes, control disabled"
        );
        return;
    }

    *control() = Some(Control {
        secret,
        clients: Vec::new(),
        clock_acks: Vec::new(),
        drawn: false,
        early_captures: Vec::new(),
        resized_captures: Vec::new(),
        windows: windows::Watch::default(),
    });
    display.create_global::<State, StilraTestControlV1, _>(1, Data(()));
    stilra_log::info!("test-control", "test control global registered");
}

/// The initial frame is drawn: answer the captures that waited for it.
pub fn first_frame(state: &mut State) {
    let early = match control().as_mut() {
        Some(control) => {
            control.drawn = true;
            std::mem::take(&mut control.early_captures)
        }
        None => return,
    };

    for object in early.iter().filter(|object| object.is_alive()) {
        capture(state, object);
    }
}

/// Draws after which a capture still meeting a frame of another size is refused.
const RESIZE_PASSES: u32 = 240;

/// A frame was drawn: retry the captures that met a frame cleared by a resize.
pub fn after_draw(state: &mut State) {
    let waiting = match control().as_mut() {
        Some(control) if !control.resized_captures.is_empty() => {
            std::mem::take(&mut control.resized_captures)
        }
        _ => return,
    };

    for (object, passes) in waiting.into_iter().filter(|(object, _)| object.is_alive()) {
        capture_after(state, &object, passes + 1);
    }
}

/// Defers a capture that arrived before the initial frame; true when deferred.
fn defer_capture(object: &StilraTestControlV1) -> bool {
    control().as_mut().is_some_and(|control| {
        if !control.drawn {
            control.early_captures.push(object.clone());
        }

        !control.drawn
    })
}

impl State {
    /// Whether any test-control client or clock acknowledgment is active.
    pub(crate) fn has_test_control_pending(&self) -> bool {
        control()
            .as_ref()
            .is_some_and(|control| !control.clients.is_empty() || !control.clock_acks.is_empty())
    }

    /// Once per main-loop pass: tell authenticated clients when the window list changed.
    pub(crate) fn flush_test_control(&mut self) {
        let mut sent = false;
        let mut guard = control();
        let Some(control) = guard.as_mut() else {
            return;
        };

        control.clients.retain(Resource::is_alive);

        if let Some(generation) = control.windows.changed(self) {
            for client in &control.clients {
                client.windows_changed(generation);
                sent = true;
            }
        }

        // Timers made due by a skip fire on this loop's next passes; acknowledge after them.
        if !control.clock_acks.is_empty()
            && !stilra_sys::vclock_control::timers_due().unwrap_or(false)
        {
            let settled = windows::settled(self);

            for client in control.clock_acks.drain(..).filter(Resource::is_alive) {
                client.clock_advanced(settled.into());
                sent = true;
            }
        }

        drop(guard);

        if sent {
            self.pointer.motion.note_client_event();
        }
    }
}

/// Constant-time comparison: the time taken leaks no prefix length.
fn matches(secret: &[u8], offered: &[u8]) -> bool {
    secret.len() == offered.len()
        && secret
            .iter()
            .zip(offered)
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

impl GlobalDispatch<StilraTestControlV1, Data<()>> for State {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<StilraTestControlV1>,
        _: &Data<()>,
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(new, Session::default());
    }

    fn can_view(client: Client, _: &Data<()>) -> bool {
        crate::handlers::security_context::unrestricted(&client)
    }
}

impl Dispatch<StilraTestControlV1, Session> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &StilraTestControlV1,
        request: Request,
        session: &Session,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let Request::Authenticate { secret } = request {
            authenticate(object, session, &secret);
            return;
        }

        if !session.authenticated.load(Ordering::Acquire) {
            object.post_error(Error::Unauthenticated, "authenticate first");
            return;
        }

        serve(state, object, request);
    }
}

fn authenticate(object: &StilraTestControlV1, session: &Session, offered: &str) {
    let mut guard = control();
    let Some(control) = guard.as_mut() else {
        return;
    };

    if !matches(&control.secret, offered.as_bytes()) {
        stilra_log::warn!("test-control", "rejected a client with a wrong secret");
        object.post_error(Error::BadSecret, "wrong secret");
        return;
    }

    session.authenticated.store(true, Ordering::Release);
    control.clients.push(object.clone());
    object.authenticated();
}

fn now_ms() -> u32 {
    (stilra_sys::time::monotonic_ns() / 1_000_000) as u32
}

fn serve(state: &mut State, object: &StilraTestControlV1, request: Request) {
    match request {
        Request::ListWindows => {
            let generation = control()
                .as_ref()
                .map_or(0, |control| control.windows.generation());
            windows::send(state, object, generation);
        }
        Request::Focus { id } => {
            if windows::find(state, id).is_none() {
                object.post_error(Error::BadWindow, format!("no window {id}"));
                return;
            }

            state.activate_toplevel(id);
        }
        Request::PointerMotion { x, y } => {
            state.serial = state.serial.wrapping_add(1);
            let (x, y) = state.logical_to_canvas((x, y));
            state.motion(now_ms(), x, y);
        }
        Request::PointerButton { button, pressed } => {
            state.serial = state.serial.wrapping_add(1);

            let value = if pressed != 0 {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            };
            state.pointer_button(now_ms(), button, value);
        }
        Request::Key { keycode, pressed } => state.key(now_ms(), keycode, pressed != 0),
        Request::CaptureFrame if defer_capture(object) => {}
        Request::CaptureFrame => capture(state, object),
        Request::QueryIdle => object.idle(windows::settled(state).into()),
        Request::AdvanceClock { ns_hi, ns_lo } => advance_clock(object, ns_hi, ns_lo),
        Request::Authenticate { .. } => {}
        _ => {}
    }
}

/// Skips session-wide virtual time (the shared page's offset, as the journey controller does;
/// the clock is not frozen, so real time keeps running). This process's timers are re-armed
/// before `advance` returns, other processes' by their page helpers; the ack follows in `flush`.
fn advance_clock(object: &StilraTestControlV1, ns_hi: u32, ns_lo: u32) {
    let dt = std::time::Duration::from_nanos((u64::from(ns_hi) << 32) | u64::from(ns_lo));

    match stilra_sys::vclock_control::advance(dt) {
        Ok(()) => {
            if let Some(control) = control().as_mut() {
                control.clock_acks.push(object.clone());
            }
        }
        Err(error) => object.unsupported("advance_clock".into(), error.to_string()),
    }
}

/// The shown frame of the headless output as XRGB8888 in a sealed memfd.
fn capture(state: &mut State, object: &StilraTestControlV1) {
    capture_after(state, object, 0);
}

/// Captures after `passes` draws of waiting for a frame of the output's size.
fn capture_after(state: &mut State, object: &StilraTestControlV1, passes: u32) {
    let (width, height) = (state.w.max(0) as u32, state.h.max(0) as u32);

    let pixels = match state.dump_gpu() {
        Ok(Some(pixels)) => pixels,
        Ok(None) => state.frame.to_vec(),
        Err(error) => {
            object.unsupported("capture_frame".into(), format!("readback failed: {error}"));
            return;
        }
    };

    // A resize clears the frame until the next draw refills it at the new size.
    if pixels.len() != (width * height * 4) as usize
        && passes < RESIZE_PASSES
        && let Some(control) = control().as_mut()
    {
        control.resized_captures.push((object.clone(), passes));
        return;
    }

    let sent = stilra_sys::memory::anonymous_file().and_then(|mut file| {
        file.write_all(&pixels)?;
        stilra_sys::memory::seal(&file)?;
        Ok(file)
    });

    match sent {
        Ok(file) if pixels.len() == (width * height * 4) as usize => {
            use std::os::fd::AsFd;
            // wl_shm format 1: XRGB8888.
            object.frame(file.as_fd(), width, height, width * 4, 1);
        }
        Ok(_) => object.unsupported("capture_frame".into(), "frame size mismatch".into()),
        Err(error) => object.unsupported("capture_frame".into(), error.to_string()),
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::matches;

    // Risk: a prefix or empty secret unlocking the control global.
    #[stilra_unit::test]
    fn secret_must_match_exactly() {
        let secret = b"0123456789abcdef0123456789abcdef";
        assert!(matches(secret, secret));
        assert!(!matches(secret, b"0123456789abcdef"));
        assert!(!matches(secret, b""));
        assert!(!matches(secret, b"0123456789abcdef0123456789abcdeX"));
    }
}
