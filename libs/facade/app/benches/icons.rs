//! The built-in icons of one window from cold caches, then a second frame of them, and a
//! disclosure arrow that turns. `peak` of the first case holds what the icons keep.
//! Run with `just bench stilra-app icons --counters`.

use stilra_app::ui::{IconKind, Painter, Rect, Rgba, Shapes};
use stilra_app::wl::Scale;
use stilra_microbench::{Bench, CountingAlloc, black_box};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const KINDS: [IconKind; 14] = [
    IconKind::Wifi(3),
    IconKind::Bluetooth,
    IconKind::VolumeHigh,
    IconKind::Bell,
    IconKind::Battery {
        level: 60,
        charging: false,
    },
    IconKind::Gear,
    IconKind::Power,
    IconKind::ChevronDown,
    IconKind::Folder,
    IconKind::Trash,
    IconKind::Search,
    IconKind::Home,
    IconKind::Close,
    IconKind::Download,
];

fn draw(shapes: &mut Shapes, pixels: &mut [u32], kinds: impl IntoIterator<Item = IconKind>) {
    let mut painter = Painter::new(pixels, (32, 32), Scale::ONE, shapes);

    for kind in kinds {
        painter.glyph(
            0,
            kind,
            Rect::new(0, 0, 32, 32),
            20,
            Rgba::opaque(255, 255, 255),
        );
    }
}

fn main() {
    let mut bench = Bench::from_args();
    let mut pixels = vec![0; 32 * 32];

    bench.run("icons/first-frame", || {
        let mut shapes = Shapes::default();
        draw(&mut shapes, &mut pixels, KINDS);
        shapes
    });

    let mut shapes = Shapes::default();
    bench.run("icons/next-frame", || {
        draw(&mut shapes, &mut pixels, KINDS);
        black_box(pixels[40])
    });

    let mut shapes = Shapes::default();
    bench.run("icons/turning-arrow", || {
        let turn = (0..=90).step_by(6).map(IconKind::ChevronTurn);
        draw(&mut shapes, &mut pixels, turn);
        black_box(pixels[40])
    });
}
