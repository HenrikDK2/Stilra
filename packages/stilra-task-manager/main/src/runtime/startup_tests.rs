#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    sync::Arc,
    time::Duration,
};
use stilra_app::wl::wayland_client::{Connection, globals::registry_queue_init};

#[test]
fn only_first_success_primes_rates_from_the_observation_time() {
    let start = 10_000_000_000;
    let mut first = Snapshot::default();
    Arc::make_mut(&mut first.detail.current).at = Duration::from_nanos(start);
    first.detail.history.push(Arc::clone(&first.detail.current));
    let reply = Ok(first.clone());
    let next = |delay| next_sample(start + delay, &Snapshot::default(), &reply);
    assert!((start + 100_000_000..=start + 250_000_000).contains(&next(0)));
    assert_eq!(next(0), next(80_000_000));
    assert_eq!(next_sample(start, &first, &reply), start + SAMPLE_NS);
    let failed = Err(io::Error::other("unavailable"));
    assert_eq!(
        next_sample(start, &Snapshot::default(), &failed),
        start + SAMPLE_NS
    );
}

/// A compositor that lists the globals a window needs, answers `sync` and reads everything else.
/// It never sends a frame callback.
fn silent_compositor(mut socket: UnixStream) -> io::Result<()> {
    let event = |socket: &mut UnixStream, object: u32, body: &[u8]| {
        // Both events used here have opcode zero.
        let size = (body.len() as u32 + 8) << 16;
        socket.write_all(&[object.to_ne_bytes(), size.to_ne_bytes()].concat())?;
        socket.write_all(body)
    };
    loop {
        let mut header = [0; 8];
        socket.read_exact(&mut header)?;
        let [object, request] = [0, 4].map(|at| {
            u32::from_ne_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
        });
        let mut body = vec![0; (request >> 16) as usize - 8];
        socket.read_exact(&mut body)?;
        let new_id = |body: &[u8]| u32::from_ne_bytes([body[0], body[1], body[2], body[3]]);

        match (object, request & 0xffff) {
            // wl_display.sync
            (1, 0) => event(&mut socket, new_id(&body), &0u32.to_ne_bytes())?,
            // wl_display.get_registry
            (1, 1) => {
                let registry = new_id(&body);
                let globals = [("wl_compositor", 4u32), ("wl_shm", 1), ("xdg_wm_base", 6)];
                for (name, (interface, version)) in (1u32..).zip(globals) {
                    let mut text = interface.as_bytes().to_vec();
                    text.resize((text.len() + 4) & !3, 0);
                    let length = interface.len() as u32 + 1;
                    let parts = [name.to_ne_bytes(), length.to_ne_bytes()].concat();
                    let body = [parts, text, version.to_ne_bytes().to_vec()].concat();
                    event(&mut socket, registry, &body)?;
                }
            }
            _ => {}
        }
    }
}

fn client() -> io::Result<Client> {
    let (server, socket) = UnixStream::pair()?;
    std::thread::spawn(move || silent_compositor(server));
    let connection = Connection::from_socket(socket).map_err(io::Error::other)?;
    let (list, events) = registry_queue_init::<Client>(&connection).map_err(io::Error::other)?;
    let globals = wl::Globals::new(list);
    let shell = DesktopShell::bind(&globals, events.handle()).map_err(io::Error::other)?;
    let (window, scale) = shell.window(Window::builder(), ());
    let frost = shell.frost(&globals);
    let look = stilra_config::Look::parse("");
    let replies = Completions::new(1)?;

    Ok(Client {
        app: crate::tests::fixture(),
        frost,
        window,
        seat: Seat::default(),
        cursor: None,
        clipboard: None,
        target: BufferedSurface::builder()
            .scale(scale)
            .format(Format::Argb8888)
            .build(),
        size: DEFAULT_SIZE,
        region: FrostRegion::default(),
        canvas: canvas::Canvas::default(),
        next_graph: None,
        shapes: Shapes::default(),
        text: Text::hermetic(),
        theme: Theme::default(),
        sample: Completions::<()>::new(1)?.lane("test-metrics", 1, |()| ())?,
        changes: Completions::new(1)?.lane("test-control", 1, perform)?,
        commands: command::Reader::new(&replies, &look.font, &look.mono)?,
        shell,
        next_sample: None,
        suspended: false,
        title: protocol::Titlebar::default(),
        configured: true,
        dirty: true,
        hover_rows: Rect::default(),
        tooltip: Rect::default(),
        closed: false,
    })
}

#[test]
fn graph_deadline_stays_armed_while_the_frame_callback_is_outstanding() {
    let mut client = client().unwrap();
    let update = |client: &mut Client| match client.update().unwrap() {
        ControlFlow::Continue(deadline) => deadline,
        ControlFlow::Break(()) => panic!("the window closed"),
    };
    // Draw the window, and load the icons it asks for.
    update(&mut client);
    while client.app.icons.has_pending() {
        update(&mut client);
    }
    assert!(!client.target.ready(), "a frame callback is outstanding");

    let due = stilra_app::wl::monotonic_ns() + SAMPLE_NS;
    client.next_graph = Some(due);
    assert_eq!(update(&mut client), Some(due));
}

#[test]
fn leaving_search_stops_caret_deadline_and_repaints() {
    let mut app = crate::tests::fixture();
    app.open_search();
    let mut dirty = false;
    assert!(
        super::search_caret(&mut app, None, monotonic_ns(), &mut dirty)
            .0
            .is_none()
    );
    assert!(dirty && app.keyboard_focus.is_none() && app.focus == Hit::Search);
}

#[test]
fn retry_runs_one_sample_even_while_paused() {
    let mut client = client().unwrap();
    client.app.paused = true;
    client.app.loading = true;
    client.receive(Err(io::Error::other("unavailable")));
    assert!(!client.can_sample());
    client.app.focus = Hit::Reset;
    client.app.key_event(wl::KeyEvent {
        key: 28,
        sym: stilra_app::keymap::ENTER,
        mods: wl::KeyMods::NONE,
        text: None,
        repeated: false,
    });
    client.handle();
    assert_eq!(client.next_sample, Some(0));
    assert!(client.can_sample());
    client.receive(Err(io::Error::other("still unavailable")));
    assert!(client.app.paused && !client.can_sample());
}
