#![cfg(feature = "ui")]

use std::{
    io::{Read, Seek, SeekFrom},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

use stilra_app_surfaces::{
    Band, NamedView, PixelCanvas,
    ui::{
        Painter, Pyramid, Rect, Shapes, Text, Theme,
        widgets::{
            ImageLayout, ImageMotion, ImageSource, ImageView, Modal, Picture, TransitionStyle,
        },
    },
    wl::{
        LayerHandler, LayerSurface, Scale, ScaleHandler, Scaling, Size,
        layer::{Layer, ZwlrLayerShellV1},
        wayland_client::{
            Connection, Proxy, delegate_noop,
            protocol::{wl_compositor::WlCompositor, wl_registry::WlRegistry, wl_shm::WlShm},
        },
        wayland_protocols::wp::{
            fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
            viewporter::client::wp_viewporter::WpViewporter,
        },
    },
};

const SCALES: [Scale; 4] = [
    Scale::ONE,
    Scale::from_units(150),
    Scale::from_units(161),
    Scale::from_units(240),
];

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

struct Pictures;

impl ImageSource for Pictures {
    fn load(&mut self, _: &Path) -> u64 {
        1
    }

    fn motion(&self) -> ImageMotion {
        ImageMotion::new(TransitionStyle::Fade, 100)
    }

    fn now(&self) -> u64 {
        0
    }
}

fn picture() -> Picture {
    let (width, height) = (700, 900);
    let pixels: Vec<u32> = (0..width * height)
        .map(|index| 0xff00_0000 | (index as u32).wrapping_mul(2_654_435_761) >> 8)
        .collect();

    Picture {
        levels: Pyramid::build(&pixels, (width, height)),
        width,
        height,
        pixels,
    }
}

fn bands_for(logical: Size, scale: Scale) -> (Size, Vec<Band>) {
    let (_socket, client) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(client).unwrap();
    let queue = connection.new_event_queue::<Client>();
    let handle = queue.handle();
    let registry = connection.display().get_registry(&handle, ());
    let compositor: WlCompositor = registry.bind(1, 4, &handle, ());
    let shm: WlShm = registry.bind(2, 1, &handle, ());
    let shell: ZwlrLayerShellV1 = registry.bind(3, 4, &handle, ());

    let mut scaling = Scaling::default();
    let manager: WpFractionalScaleManagerV1 = registry.bind(4, 1, &handle, ());
    let viewporter: WpViewporter = registry.bind(5, 1, &handle, ());
    scaling.set_fractional_manager(manager);
    scaling.set_viewporter(viewporter);

    let layer =
        LayerSurface::builder(Layer::Overlay)
            .size(logical)
            .build(&compositor, &shell, &handle, 1);
    let mut view = NamedView::new(1, layer, &scaling, &handle);
    view.ceil_buffer();
    view.set_fallback(scale);
    view.configure(logical);
    let _ = view.surface().id();

    let mut physical = Size::default();
    let mut collected = Vec::new();
    let painted = view
        .paint_bands(&shm, &handle, |_, size, bands| {
            physical = size;
            collected.extend(bands);
        })
        .unwrap();
    assert!(painted);
    (physical, collected)
}

/// The image viewer in a padded buffer, during a transition and settled.
#[test]
fn bands_show_what_one_paint_shows() {
    let theme = Theme::default();
    let mut text = Text::hermetic();
    let logical = Size::new(921, 687);
    let full = Rect::new(0, 0, 921, 687);
    let layout = ImageLayout::new(full, true);
    let mut view = ImageView::new(vec![PathBuf::from("/a.png")], 0, &mut Pictures);
    assert!(view.receive(1, Some(picture()), 0));

    for scale in SCALES {
        let (physical, bands) = bands_for(logical, scale);
        let stride = physical.width as usize;

        for now in [0, 40, 1_000] {
            let background = 0x1234_5678;
            let mut paint = |painter: &mut Painter| {
                view.paint(&mut painter.widgets(&mut text, &theme), &layout, now);
                let corner = Rect::new(860, 640, 80, 80);
                Modal::at(corner, 1).paint_card(&mut painter.widgets(&mut text, &theme));
            };
            let mut shapes = Shapes::default();
            let mut whole = vec![background; physical.area()];
            paint(&mut Painter::in_buffer(
                &mut whole,
                (921, 687),
                (physical.width, physical.height),
                scale,
                &mut shapes,
            ));

            let (mut memory, mut file) =
                stilra_app_surfaces::OutputMemory::new(physical.area() * 4).unwrap();
            let mut canvas = PixelCanvas::default();

            for &Band {
                logical,
                physical: area,
            } in &bands
            {
                canvas.paint_band((area, stride), &mut memory, |pixels| {
                    pixels.fill(background);
                    let painter =
                        &mut Painter::in_band(pixels, (logical, area), scale, &mut shapes);
                    paint(painter);
                });
            }

            file.seek(SeekFrom::Start(0)).unwrap();
            let mut bytes = vec![0u8; physical.area() * 4];
            file.read_exact(&mut bytes).unwrap();
            let banded: Vec<u32> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_ne_bytes)
                .collect();

            let differs = whole.iter().zip(&banded).position(|(a, b)| a != b);
            let at = differs.map(|index| (index % stride, index / stride));
            assert_eq!(at, None, "{scale:?} {now} {physical:?}");
        }
    }
}
