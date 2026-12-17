//! `journey-wm`: wm's test fixture in a process of its own, served over the control
//! socket on stdin (`stilra_wm_control::wire`) for the app crates' journeys. The first
//! request boots the fixture and is answered with its wakeup descriptor and the frame file
//! that carries each `Frame` reply's pixels; each later request is one fixture call. End of input drops the fixture and exits.

use std::{
    fs::File,
    io,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::{fs::FileExt, net::UnixStream},
    },
    time::Duration,
};
use stilra_wm_control::{
    Compositor, Control,
    wire::{self, Request, Wire},
};
use wm::testing::{ClientId, Fixture};

fn main() {
    let stdin = io::stdin().as_fd().try_clone_to_owned();
    let stream = UnixStream::from(stdin.expect("journey-wm: the control socket on stdin"));
    let Some(Request::Boot(options)) = next(&stream) else {
        panic!("journey-wm: the first request boots the fixture");
    };
    let mut fixture = Fixture::with_options(options);
    let frames = stilra_sys::memory::anonymous_file_named(c"stilra:journey-frames")
        .expect("journey-wm: the frame file");
    reply(&stream, &(), &[fixture.wakeups(), frames.as_fd()]);

    while let Some(request) = next(&stream) {
        serve(&mut fixture, &stream, &frames, request);
    }
}

fn next(stream: &UnixStream) -> Option<Request> {
    let mut fds = Vec::new();
    let payload = wire::receive(stream, &mut fds).expect("journey-wm: read a request")?;

    Some(wire::decode(&payload).expect("journey-wm: decode a request"))
}

fn reply(stream: &UnixStream, value: &impl Wire, fds: &[BorrowedFd<'_>]) {
    wire::send(stream, value, fds).expect("journey-wm: send a reply");
}

fn serve(fixture: &mut Fixture, stream: &UnixStream, frames: &File, request: Request) {
    let out = |value: &dyn Erased| value.reply(stream);

    match request {
        Request::Boot(_) => panic!("journey-wm: the fixture is booted once"),
        Request::Windows => out(&fixture.windows()),
        Request::Focused => out(&fixture.focused()),
        Request::Workspace => out(&fixture.workspace()),
        Request::Animation => out(&fixture.animation()),
        Request::Input(input) => out(&fixture.input(input)),
        Request::Frame => {
            let frame = fixture.frame();
            let written = frames.write_all_at(&frame.bgra, 0);
            written.expect("journey-wm: write the frame file");
            out(&(frame.width, frame.height));
        }
        Request::Advance(nanos) => out(&fixture.advance(Duration::from_nanos(nanos))),
        Request::Layers => out(&fixture.layers()),
        Request::ConnectExternal => {
            let socket = fixture.connect_external();
            reply(stream, &(), &[socket.as_fd()]);
        }
        Request::ConnectPortal => {
            let socket = fixture.connect_portal();
            reply(stream, &(), &[socket.as_fd()]);
        }
        Request::SignalsHdr => out(&fixture.signals_hdr()),
        Request::Codes => {
            let codes = fixture.codes();
            let written = frames.write_all_at(&codes.le_bytes(), 0);
            written.expect("journey-wm: write the codes");
            out(&((codes.width, codes.height), codes.maxval));
        }
        Request::Ctl(line) => out(&fixture.ctl(&line)),
        Request::ReloadConfig => out(&fixture.reload_config()),
        Request::SetLockRecovery(recovery) => {
            out(&Compositor::set_lock_recovery(fixture, recovery));
        }
        Request::StartProfile => out(&Compositor::start_profile(fixture)),
        Request::StopProfile => out(&Compositor::stop_profile(fixture)),
        Request::AddClient => out(&(fixture.add_client().0 as u64)),
        Request::CreateWindow(client, app_id, color) => {
            let client = fixture.client(ClientId(client as usize));
            out(&(client.create_window(&app_id, color).0 as u64));
        }
        Request::Vulkan => out(&fixture.vulkan()),
        Request::GpuFallback => out(&fixture.gpu_fallback()),
        Request::ComposedOnGpu => out(&fixture.composed_on_gpu()),
        Request::LoseDeviceOnNextSubmit => out(&fixture.lose_device_on_next_submit()),
        Request::DeviceLossPending => out(&fixture.device_loss_pending()),
        Request::LoginReveal(content) => out(&fixture.login_reveal(content)),
    }
}

/// A reply value of any [`Wire`] type, sent without descriptors.
trait Erased {
    fn reply(&self, stream: &UnixStream);
}

impl<T: Wire> Erased for T {
    fn reply(&self, stream: &UnixStream) {
        reply(stream, self, &[]);
    }
}
