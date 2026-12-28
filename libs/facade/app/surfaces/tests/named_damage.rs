//! Verify multi-rect damage submission and banded canvas copies on NamedView over a private Wayland socket.
#![cfg(feature = "ui")]

use std::{
    io::{Read, Seek, SeekFrom, Write},
    os::unix::net::UnixStream,
};

use stilra_app_surfaces::{
    Band, NamedView, OutputMemory, PixelCanvas,
    ui::Rect,
    wl::{
        LayerHandler, LayerSurface, Scale, ScaleHandler, Scaling, Size,
        layer::{Layer, ZwlrLayerShellV1},
        wayland_client::{
            Connection, EventQueue, Proxy, delegate_noop,
            protocol::{wl_compositor::WlCompositor, wl_registry::WlRegistry, wl_shm::WlShm},
        },
    },
};

struct Client;

impl LayerHandler for Client {
    type Key = u32;
    fn layer_configure(&mut self, _: u32, _: Size) {}
    fn layer_closed(&mut self, _: u32) {}
}

impl ScaleHandler for Client {
    type Key = u32;
    fn scale_changed(&mut self, _: u32, _: Scale) {}
}

stilra_app_surfaces::wl::delegate_core!(Client);
stilra_app_surfaces::wl::delegate_layer!(Client);
stilra_app_surfaces::wl::delegate_scaling!(Client);
delegate_noop!(Client: ignore WlRegistry);

struct Peer {
    socket: UnixStream,
    queue: EventQueue<Client>,
    shm: WlShm,
    view: NamedView<u32>,
}

impl Peer {
    fn new(surface_version: u32, size: Size) -> Self {
        let (socket, client) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        let queue = connection.new_event_queue();
        let handle = queue.handle();
        let registry = connection.display().get_registry(&handle, ());
        let compositor: WlCompositor = registry.bind(1, surface_version, &handle, ());
        let shm: WlShm = registry.bind(2, 1, &handle, ());
        let shell: ZwlrLayerShellV1 = registry.bind(3, 4, &handle, ());
        let layer =
            LayerSurface::builder(Layer::Overlay)
                .size(size)
                .build(&compositor, &shell, &handle, 1);
        let mut view = NamedView::new(1, layer, &Scaling::default(), &handle);
        view.configure(size);

        let mut peer = Self {
            socket,
            queue,
            shm,
            view,
        };
        // Drain the layer-shell setup commit sent by LayerSurface::build.
        peer.read_commit();
        peer
    }

    fn release(&mut self, buffer: u32) {
        let bytes = [buffer, 8u32 << 16].map(u32::to_ne_bytes);
        self.socket.write_all(bytes.as_flattened()).unwrap();
        self.queue.prepare_read().unwrap().read().unwrap();
        self.queue.dispatch_pending(&mut Client).unwrap();
    }

    fn read_commit(&mut self) -> (Option<u32>, Vec<(u16, [i32; 4])>) {
        self.queue.flush().unwrap();
        let surface_id = self.view.surface().id().protocol_id();
        let mut buffer = None;
        let mut damages = Vec::new();

        loop {
            let mut header = [0; 8];
            self.socket.read_exact(&mut header).unwrap();
            let id = u32::from_ne_bytes(header[..4].try_into().unwrap());
            let request = u32::from_ne_bytes(header[4..].try_into().unwrap());
            let mut body = vec![0; (request >> 16) as usize - 8];
            self.socket.read_exact(&mut body).unwrap();

            if id != surface_id {
                continue;
            }

            match request as u16 {
                1 => buffer = Some(u32::from_ne_bytes(body[..4].try_into().unwrap())),
                opcode @ (2 | 9) => {
                    let rect = std::array::from_fn(|i| {
                        i32::from_ne_bytes(body[i * 4..i * 4 + 4].try_into().unwrap())
                    });
                    damages.push((opcode, rect));
                }
                6 => return (buffer, damages),
                _ => {}
            }
        }
    }

    fn paint(&mut self) -> (u32, Vec<(u16, [i32; 4])>) {
        let queue = self.queue.handle();
        let painted = self.view.paint(&self.shm, &queue, |_, _| {}).unwrap();
        assert!(painted);
        let (buffer, damages) = self.read_commit();
        (buffer.unwrap(), damages)
    }
}

#[test]
fn disjoint_rects_submit_separately_without_union_collapse() {
    let size = Size::new(360, 320);

    for (version, scale) in [(4, 1), (4, 2), (3, 2)] {
        let mut peer = Peer::new(version, size);
        peer.view.set_fallback(Scale::from_integer(scale));
        let (first, initial) = peer.paint();
        assert_eq!(initial, [(2, [0, 0, 360, 320])]);
        assert!(peer.view.damage().is_none());
        assert!(!peer.view.pending());

        let bar1 = Rect::new(11, 0, 338, 4);
        let bar2 = Rect::new(11, 108, 338, 4);
        let bar3 = Rect::new(11, 216, 338, 4);
        peer.view.invalidate_rect(bar1);
        peer.view.invalidate_rect(bar2);
        peer.view.invalidate_rect(bar3);
        assert_eq!(peer.view.damage(), Some([bar1, bar2, bar3].as_slice()));

        let (second, damages) = peer.paint();
        assert_ne!(first, second);
        assert!(peer.view.damage().is_none());
        assert!(!peer.view.pending());

        if version == 4 {
            let expected: Vec<_> = [bar1, bar2, bar3]
                .into_iter()
                .map(|r| {
                    let s = r.scaled(Scale::from_integer(scale));
                    (9, [s.x, s.y, s.width, s.height])
                })
                .collect();
            assert_eq!(damages, expected);
        } else {
            assert_eq!(damages.len(), 3);
            assert!(
                damages
                    .iter()
                    .all(|&(opcode, rect)| opcode == 2 && rect[3] <= 6)
            );
        }

        peer.release(first);
        peer.release(second);
    }
}

#[test]
fn empty_rects_are_ignored_and_full_invalidation_dominates() {
    let size = Size::new(100, 100);
    let mut peer = Peer::new(4, size);
    let (first, _) = peer.paint();
    peer.release(first);

    peer.view.invalidate_rect(Rect::new(10, 10, 0, 4));
    assert!(!peer.view.pending());
    assert!(peer.view.damage().is_none());

    peer.view.invalidate_rect(Rect::new(-2, -1, 12, 5));
    let (second, clipped) = peer.paint();
    assert_eq!(clipped, [(9, [0, 0, 10, 4])]);
    peer.release(second);

    peer.view.invalidate_rect(Rect::new(10, 10, 8, 4));
    peer.view.invalidate();
    peer.view.invalidate_rect(Rect::new(40, 40, 8, 4));
    assert!(peer.view.damage().is_none());
    let (third, full) = peer.paint();
    assert_eq!(full, [(2, [0, 0, 100, 100])]);
    peer.release(third);
}

#[test]
fn paint_bands_tracks_each_disjoint_rect_across_double_buffers() {
    let size = Size::new(200, 200);
    let mut peer = Peer::new(4, size);
    let queue = peer.queue.handle();

    // Frame 0 primes slot 0 while held by the compositor.
    assert!(
        peer.view
            .paint_bands(&peer.shm, &queue, |_, _, _| {})
            .unwrap()
    );
    let slot0 = peer.read_commit().0.unwrap();

    // Frame 1 damages two far-apart bars while slot 0 is still held, so slot 1 is acquired
    // (fresh, full paint) and slot 0's history records only those two disjoint bars.
    let top = Rect::new(10, 2, 180, 4);
    let bottom = Rect::new(10, 180, 180, 4);
    peer.view.invalidate_rect(top);
    peer.view.invalidate_rect(bottom);
    assert!(
        peer.view
            .paint_bands(&peer.shm, &queue, |_, _, _| {})
            .unwrap()
    );
    let (slot1, wire_1) = peer.read_commit();
    let slot1 = slot1.unwrap();
    assert_ne!(slot0, slot1);
    assert_eq!(wire_1, [(9, [10, 2, 180, 4]), (9, [10, 180, 180, 4])]);

    // Frame 2 releases slot 0 and damages only a middle bar; slot 0 must repaint Frame 1's
    // two bars plus Frame 2's bar without collapsing them into a union.
    peer.release(slot0);
    let middle = Rect::new(10, 90, 180, 4);
    peer.view.invalidate_rect(middle);
    let mut bands = Vec::new();
    assert!(
        peer.view
            .paint_bands(&peer.shm, &queue, |_, _, lacking| {
                bands.extend(lacking.map(|band| band.logical));
            })
            .unwrap()
    );
    assert_eq!(bands, [top, bottom, middle]);
    let (presented, wire_2) = peer.read_commit();
    assert_eq!(presented, Some(slot0));
    assert_eq!(wire_2, [(9, [10, 90, 180, 4])]);
    peer.release(slot1);
}

#[test]
fn pixel_canvas_paint_bands_copies_only_requested_bands_unless_full() {
    let size = Size::new(8, 6);
    let (mut memory, mut file) = OutputMemory::new(size.area() * 4).unwrap();
    let mut canvas = PixelCanvas::default();

    let read_pixels = |file: &mut std::fs::File| -> Vec<u32> {
        file.seek(SeekFrom::Start(0)).unwrap();
        let mut bytes = vec![0u8; size.area() * 4];
        file.read_exact(&mut bytes).unwrap();
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_ne_bytes)
            .collect()
    };

    // Initial full copy fills target with 0x1111_1111.
    canvas.paint_bands(size, &mut memory, std::iter::empty(), |pixels| {
        pixels.fill(0x1111_1111);
        true
    });
    assert_eq!(read_pixels(&mut file), vec![0x1111_1111; size.area()]);

    // Partial copy modifies every canvas pixel, but only copies the requested band.
    let strip = Rect::new(2, 1, 4, 2);
    let band = Band {
        logical: strip,
        physical: strip,
    };
    canvas.paint_bands(size, &mut memory, [band], |pixels| {
        pixels.fill(0x2222_2222);
        false
    });

    let actual = read_pixels(&mut file);

    for y in 0..6 {
        for x in 0..8 {
            let expected = if (2..6).contains(&x) && (1..3).contains(&y) {
                0x2222_2222
            } else {
                0x1111_1111
            };

            assert_eq!(actual[y * 8 + x], expected, "pixel ({x}, {y})");
        }
    }
}
