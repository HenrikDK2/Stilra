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
    Codes, Compositor, Control, Frame,
    wire::{self, Request, Wire},
};
use wm_journey::testing::{ClientId, Fixture};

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
            write_frame(frames, &frame).expect("journey-wm: write the frame file");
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
            write_codes(frames, &codes).expect("journey-wm: write the codes");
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

/// Reuse the descriptor sent at boot. Publish the exact length before the
/// synchronous reply so switching formats cannot expose stale trailing pixels.
fn write_frame(file: &File, frame: &Frame) -> io::Result<()> {
    let length = frame
        .width
        .checked_mul(frame.height)
        .and_then(|n| n.checked_mul(4));

    if length != Some(frame.bgra.len()) {
        return Err(io::Error::other("invalid BGRA frame length"));
    }

    file.write_all_at(&frame.bgra, 0)?;
    file.set_len(frame.bgra.len() as u64)
}

const SAMPLES: usize = 16 * 1024;

fn write_codes(file: &File, codes: &Codes) -> io::Result<()> {
    if codes.width.checked_mul(codes.height) != Some(codes.rgb.len())
        || !matches!(codes.maxval, 255 | 1023)
    {
        return Err(io::Error::other("invalid output code dimensions or format"));
    }

    // Bound conversion storage independently of resolution. Never reinterpret
    // native-endian pixels as wire bytes.
    let mut scratch = [[0u8; 2]; SAMPLES];
    let mut at = 0;

    for chunk in codes.rgb.as_flattened().chunks(SAMPLES) {
        let pairs = &mut scratch[..chunk.len()];

        for (pair, code) in pairs.iter_mut().zip(chunk) {
            *pair = code.to_le_bytes();
        }

        let bytes = pairs.as_flattened();
        file.write_all_at(bytes, at)?;
        at += bytes.len() as u64;
    }

    file.set_len(at)
}

#[test]
fn alternating_replies_share_one_descriptor_with_exact_lengths() {
    let (host, peer) = UnixStream::pair().unwrap();
    let file = stilra_sys::memory::anonymous_file().unwrap();
    reply(&host, &(), &[file.as_fd()]);
    let mut fds = Vec::new();
    wire::receive(&peer, &mut fds).unwrap().unwrap();
    let [fd] = fds.try_into().unwrap();
    let received = File::from(fd);

    let width = SAMPLES + 1;
    let frame = Frame {
        width,
        height: 1,
        bgra: vec![0xab; width * 4],
    };
    let codes = Codes {
        width,
        height: 1,
        maxval: 1023,
        rgb: vec![[1, 256, 1023]; width],
    };

    let read = |expected: &[u8]| {
        assert_eq!(received.metadata().unwrap().len(), expected.len() as u64);
        let mut bytes = vec![0; expected.len()];
        received.read_exact_at(&mut bytes, 0).unwrap();
        assert_eq!(bytes, expected);
    };

    for _ in 0..2 {
        write_frame(&file, &frame).unwrap();
        reply(&host, &(frame.width, frame.height), &[]);
        let message = wire::receive(&peer, &mut Vec::new()).unwrap().unwrap();
        assert_eq!(
            wire::decode::<(usize, usize)>(&message).unwrap(),
            (width, 1)
        );
        read(&frame.bgra);

        write_codes(&file, &codes).unwrap();
        reply(&host, &((codes.width, codes.height), codes.maxval), &[]);
        let message = wire::receive(&peer, &mut Vec::new()).unwrap().unwrap();
        assert_eq!(
            wire::decode::<((usize, usize), u16)>(&message).unwrap(),
            ((width, 1), 1023)
        );
        read(&codes.le_bytes());
    }
}

#[test]
fn invalid_formats_do_not_replace_the_last_payload() {
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.write_all_at(b"ok", 0).unwrap();
    let frame = Frame {
        width: usize::MAX,
        height: 1,
        bgra: Vec::new(),
    };
    assert!(write_frame(&file, &frame).is_err());
    let mut codes = Codes {
        width: 1,
        height: 1,
        maxval: 255,
        rgb: Vec::new(),
    };
    assert!(write_codes(&file, &codes).is_err());
    codes.rgb.push([0; 3]);
    codes.maxval = 42;
    assert!(write_codes(&file, &codes).is_err());

    let mut actual = [0; 2];
    file.read_exact_at(&mut actual, 0).unwrap();
    assert_eq!(actual, *b"ok");
    codes.maxval = 255;
    write_codes(&file, &codes).unwrap();
    assert_eq!(file.metadata().unwrap().len(), 6);
}
