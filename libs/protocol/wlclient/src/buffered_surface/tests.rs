//! Exercise callback and buffer-release races independently on a private socket.

use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
};

use wayland_client::{
    Connection, EventQueue, delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_registry::WlRegistry},
};

use super::*;

struct Client;
crate::delegate_core!(Client);
delegate_noop!(Client: ignore WlRegistry);

struct Peer {
    socket: UnixStream,
    queue: EventQueue<Client>,
    surface: WlSurface,
    shm: WlShm,
}

impl Peer {
    fn new() -> Self {
        Self::with_version(4)
    }

    fn with_version(version: u32) -> Self {
        let (socket, client) = UnixStream::pair().unwrap();
        socket.set_nonblocking(true).unwrap();
        let connection = Connection::from_socket(client).unwrap();
        let queue = connection.new_event_queue();
        let handle = queue.handle();
        let registry = connection.display().get_registry(&handle, ());
        let compositor: WlCompositor = registry.bind(1, version, &handle, ());
        Self {
            socket,
            queue,
            surface: compositor.create_surface(&handle, ()),
            shm: registry.bind(2, 1, &handle, ()),
        }
    }

    // Both events have opcode zero. Only wl_callback.done carries data.
    fn event(&mut self, id: u32, timestamp: Option<u32>) {
        let size = if timestamp.is_some() { 12u32 } else { 8 };
        let bytes = [id, size << 16, timestamp.unwrap_or_default()].map(u32::to_ne_bytes);
        self.socket
            .write_all(&bytes.as_flattened()[..size as usize])
            .unwrap();
        self.queue.prepare_read().unwrap().read().unwrap();
        self.queue.dispatch_pending(&mut Client).unwrap();
    }

    // Read the attached buffer and optional callback IDs from the actual
    // wl_surface requests, so duplicate frame requests also fail the test.
    fn commit(&mut self, target: &mut BufferedSurface, size: Size) -> (u32, Option<u32>) {
        let queue = self.queue.handle();
        let frame = target
            .acquire(&self.surface, size, &self.shm, &queue)
            .unwrap()
            .unwrap();
        frame.present_with(SurfaceDamage::Full, true, |_| {});
        self.read_commit(|_, _| {})
    }

    fn read_commit(&mut self, mut inspect: impl FnMut(u16, &[u8])) -> (u32, Option<u32>) {
        self.queue.flush().unwrap();

        let mut buffer = None;
        let mut callback = None;
        loop {
            let mut header = [0; 8];
            self.socket.read_exact(&mut header).unwrap();
            let id = u32::from_ne_bytes(header[..4].try_into().unwrap());
            let request = u32::from_ne_bytes(header[4..].try_into().unwrap());
            let mut body = vec![0; (request >> 16) as usize - 8];
            self.socket.read_exact(&mut body).unwrap();
            if id == self.surface.id().protocol_id() {
                inspect(request as u16, &body);
                let object = || u32::from_ne_bytes(body[..4].try_into().unwrap());
                match request as u16 {
                    1 => buffer = Some(object()),
                    3 => assert!(callback.replace(object()).is_none()),
                    6 => return (buffer.unwrap(), callback),
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn release_allows_only_one_input_commit_until_callback() {
    let mut peer = Peer::new();
    let mut target = BufferedSurface::builder().build();
    let size = Size::new(8, 8);
    let (buffer, callback) = peer.commit(&mut target, size);
    target.request_input_repaint();
    assert!(!target.can_repaint(size));
    peer.event(buffer, None);
    assert!(!target.ready());
    assert!(!target.can_repaint(Size::new(9, 8)));
    assert!(target.can_repaint(size));
    // A discarded lease neither grows the ring nor uses up the opportunity.
    let queue = peer.queue.handle();
    {
        let lease = target
            .acquire_away_from(&peer.surface, size, &peer.shm, &queue, |_| true)
            .unwrap()
            .unwrap();
        assert_eq!(lease.slot_count(), 1);
    }
    assert!(target.can_repaint(size));
    assert_eq!(peer.commit(&mut target, size), (buffer, None));
    peer.event(buffer, None);
    for _ in 0..8 {
        target.request_input_repaint();
        assert!(!target.can_repaint(size));
    }
    peer.event(callback.unwrap(), Some(1));
    assert!(target.ready());
    let (next, callback) = peer.commit(&mut target, size);
    assert!(callback.is_some());
    peer.event(next, None);
    assert!(!target.can_repaint(size));
    target.request_input_repaint();
    assert!(target.can_repaint(size));
    // Presenting without requesting a new callback still spends this repaint.
    target
        .acquire(&peer.surface, size, &peer.shm, &queue)
        .unwrap()
        .unwrap()
        .present(SurfaceDamage::Full);
    peer.queue.flush().unwrap();
    peer.event(next, None);
    target.request_input_repaint();
    assert!(!target.can_repaint(size));
}

#[test]
fn stale_callback_cannot_restart_painting_after_reset() {
    let mut peer = Peer::new();
    let mut target = BufferedSurface::builder().build();
    let size = Size::new(8, 8);
    let (_, stale) = peer.commit(&mut target, size);
    target.request_input_repaint();
    target.reset();
    let (first, callback) = peer.commit(&mut target, size);
    peer.event(stale.unwrap(), Some(1));
    assert!(!target.ready());
    peer.event(callback.unwrap(), Some(2));
    let (second, _) = peer.commit(&mut target, size);
    assert_ne!(first, second);
    target.request_input_repaint();
    assert!(!target.can_repaint(size));
    peer.event(first, None);
    assert!(target.can_repaint(size));
    assert_eq!(peer.commit(&mut target, size), (first, None));
    peer.event(second, None);
    target.request_input_repaint();
    assert!(!target.can_repaint(size));
}

#[test]
fn separate_regions_share_one_paced_commit_on_modern_and_legacy_surfaces() {
    for version in [3, 4] {
        let mut peer = Peer::with_version(version);
        let mut target = BufferedSurface::<u32>::builder().build();
        target.set_integer_scale(2);
        let queue = peer.queue.handle();
        let size = Size::new(32, 32);
        let mut frame = target
            .acquire(&peer.surface, size, &peer.shm, &queue)
            .unwrap()
            .unwrap();
        *frame.pixels().1 = 42;
        frame.damage(SurfaceDamage::Buffer {
            x: 4,
            y: 4,
            width: 8,
            height: 8,
        });
        frame.present_regions([48, 56].map(|x| SurfaceDamage::Buffer {
            x,
            y: 4,
            width: 8,
            height: 8,
        }));
        let mut requests = Vec::new();
        let (buffer, callback) = peer.read_commit(|opcode, body| {
            if matches!(opcode, 2 | 9) {
                let rect: [i32; 4] = std::array::from_fn(|i| {
                    i32::from_ne_bytes(body[i * 4..i * 4 + 4].try_into().unwrap())
                });
                requests.push((opcode, rect));
            }
        });
        if version == 4 {
            assert_eq!(
                requests,
                [(9, [4, 4, 8, 8]), (9, [48, 4, 8, 8]), (9, [56, 4, 8, 8])]
            );
        } else {
            assert_eq!(
                requests,
                [(2, [1, 1, 5, 5]), (2, [23, 1, 5, 5]), (2, [27, 1, 5, 5])]
            );
        }
        peer.event(buffer, None);
        assert!(!target.ready());
        peer.event(callback.unwrap(), Some(1));
        assert!(target.ready());
        let mut next = target
            .acquire(&peer.surface, size, &peer.shm, &queue)
            .unwrap()
            .unwrap();
        assert_eq!(*next.pixels().1, 42);
    }
}
