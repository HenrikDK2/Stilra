use stilra_raster::{Canvas, Cap, Color, FillRule, Icon, IconKind::*, Mask, Path, Rect};

/// Icon sheet layout: rows of 24 px cells.
const ICON_CELL: usize = 24;
const SHEET_COLUMNS: usize = 10;
const SHEET_WIDTH: usize = 240;
const SHEET_HEIGHT: usize = 120;

/// 64-bit FNV-1a hash, used to pin rendered output.
fn fnv1a(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

/// Encode opaque XRGB pixels as a binary PPM image.
fn ppm(surface: &[u32], width: usize, height: usize) -> Vec<u8> {
    let mut image = format!("P6\n{width} {height}\n255\n").into_bytes();

    for pixel in surface {
        image.extend_from_slice(&pixel.to_be_bytes()[1..]);
    }

    image
}

/// Assert that total mask coverage, in pixels, is within 0.5% of `expected`.
fn assert_coverage(mask: &Mask, expected: f64) {
    let measured = mask
        .pixels
        .iter()
        .map(|&alpha| f64::from(alpha) / 255.)
        .sum::<f64>();

    assert!(
        (measured - expected).abs() <= 0.005 * expected,
        "{measured} vs {expected}"
    );
}

#[test]
fn icon_sheet() {
    let icons = [
        Wifi(0),
        Wifi(1),
        Wifi(2),
        Wifi(3),
        WifiOff,
        Ethernet,
        EthernetOff,
        Vpn,
        Bluetooth,
        VolumeMute,
        VolumeLow,
        VolumeHigh,
        Brightness,
        Bell,
        Battery {
            level: 0,
            charging: false,
        },
        Battery {
            level: 80,
            charging: false,
        },
        Battery {
            level: 100,
            charging: true,
        },
        Lock,
        Gear,
        Power,
        ChevronLeft,
        ChevronRight,
        ChevronDown,
        ChevronUp,
        Play,
        Pause,
        Previous,
        Next,
        Moon,
        DoNotDisturb,
        Headphones,
        Speaker,
        Monitor,
        GridLauncher,
        Tile,
        Floating,
        Expand,
        Collapse,
        Check,
        Plus,
        Microphone,
        MicrophoneOff,
        Logout,
        Restart,
    ];

    let mut surface = vec![0xff14161c; SHEET_WIDTH * SHEET_HEIGHT];
    let mut canvas = Canvas::new(
        &mut surface,
        SHEET_WIDTH as u32,
        SHEET_HEIGHT as u32,
        SHEET_WIDTH,
    );

    for (index, icon) in icons.into_iter().enumerate() {
        let x = index % SHEET_COLUMNS * ICON_CELL;
        let y = index / SHEET_COLUMNS * ICON_CELL;
        let cell = Rect::new(x as i32, y as i32, ICON_CELL as u32, ICON_CELL as u32);
        Icon::draw(&mut canvas, icon, cell, Color::from_rgba(0xf7b54aff));
    }

    let hash = fnv1a(ppm(&surface, SHEET_WIDTH, SHEET_HEIGHT));
    assert_eq!(hash, 2_496_892_190_978_372_086);
}

#[test]
fn shape_coverage() {
    let mut mask = Mask::new(100, 100);
    let mut path = Path::new();

    // Circle of radius 30.
    path.circle(42.4, 43.2, 30.);
    mask.fill(&path, FillRule::NonZero);
    assert_coverage(&mask, 900. * std::f64::consts::PI);

    // Two 40x30 rectangles overlapping by 20x30: union, then even-odd hole.
    path.clear();

    for x in [5.2, 25.2] {
        path.rounded_rect(x, 5.25, 40., 30., [0.; 4]);
    }

    mask.fill(&path, FillRule::NonZero);
    assert_coverage(&mask, 1800.);
    mask.fill(&path, FillRule::EvenOdd);
    assert_coverage(&mask, 1200.);

    // Line of length 50 stroked 8 wide, with and without round caps.
    path.clear();
    path.move_to(21.3, 25.7);
    path.line_to(61.3, 55.7);
    mask.stroke(&path, 8., Cap::Butt);
    assert_coverage(&mask, 400.);
    mask.stroke(&path, 8., Cap::Round);
    assert_coverage(&mask, 400. + 16. * std::f64::consts::PI);

    // Self-intersecting bow tie: two triangles of area 400.
    path.clear();
    path.move_to(10., 10.);
    path.line_to(50., 50.);
    path.line_to(10., 50.);
    path.line_to(50., 10.);
    mask.fill(&path, FillRule::EvenOdd);
    assert_coverage(&mask, 800.);
}

#[test]
fn clipped_composition() {
    let mut pixels = [0xff0000ff; 20];
    let mut canvas = Canvas::new(&mut pixels, 3, 4, 5);
    canvas.set_clip(Rect::new(1, 1, 1, 2));
    canvas.blit(&[0x00ff0000, 0xff00ff00], 2, 1, Rect::new(0, 0, 3, 4));
    canvas.hairline(0, 2, 3, false, Color::from_rgba(0xff000080));

    // Only the two clipped pixels change; the hairline blends over the blit.
    assert_eq!(pixels[6], 0xff00807f);
    assert_eq!(pixels[11], 0xff80403f);
    assert_eq!(
        pixels.iter().filter(|&&pixel| pixel == 0xff0000ff).count(),
        18
    );
}

#[test]
fn rounded_surface_shadow() {
    let mut path = Path::new();
    path.rounded_rect(24., 24., 64., 64., [0., 4., 8., 16.]);
    let size = 112;
    let mut mask = Mask::new(size, size);
    mask.fill(&path, FillRule::NonZero);
    let sharp = mask.pixels.clone();
    mask.shadow(&path, 4.);

    // Blurring keeps total coverage within 0.5%.
    let coverage = |pixels: &[u8]| pixels.iter().map(|&alpha| i64::from(alpha)).sum::<i64>();
    assert!((coverage(&sharp) - coverage(&mask.pixels)).abs() < coverage(&sharp) / 200);

    let alpha_at = |x: usize, y: usize| mask.pixels[y * size + x];
    assert_eq!(alpha_at(56, 56), 255);
    assert_eq!(alpha_at(0, 56), 0);
    assert!(alpha_at(20, 56) > 0);

    // The sharp top-left corner keeps more coverage than the rounder bottom-left.
    assert!(alpha_at(24, 24) > alpha_at(24, 87));
}

#[test]
fn draw_premultiplied_blends_and_clips_without_resampling() {
    let mut pixels = vec![0xff000000u32; 4 * 2];
    let mut canvas = Canvas::new(&mut pixels, 4, 2, 4);
    canvas.set_clip(Rect::new(1, 0, 2, 2));
    // Opaque red, transparent, half-alpha white (premultiplied), opaque blue.
    let source = [0xffff0000, 0x00000000, 0x80808080, 0xff0000ff];
    canvas.draw_premultiplied(&source, 2, 2, 0, 0);

    // Column 0 is clipped away; column 1 shows the second source column.
    assert_eq!(pixels[0], 0xff000000);
    assert_eq!(pixels[1], 0xff000000);
    assert_eq!(pixels[4], 0xff000000);
    assert_eq!(pixels[5], 0xff0000ff);
    assert_eq!(pixels[2], 0xff000000);
}

#[test]
fn draw_premultiplied_source_over_partial_alpha() {
    let mut pixels = vec![0xff000000u32];
    let mut canvas = Canvas::new(&mut pixels, 1, 1, 1);
    canvas.draw_premultiplied(&[0x80808080], 1, 1, 0, 0);
    assert_eq!(pixels[0] >> 24, 255);
    assert!((0x7f..=0x81).contains(&(pixels[0] & 255)));
}
