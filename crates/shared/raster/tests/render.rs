use shared_raster::{Canvas, Cap, Color, FillRule, Icon, IconKind::*, Mask, Path, Rect};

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
    ];
    let mut surface = vec![0xff14161c; 240 * 96];
    let mut canvas = Canvas::new(&mut surface, 240, 96, 240);
    for (index, icon) in icons.into_iter().enumerate() {
        Icon::draw(
            &mut canvas,
            icon,
            Rect::new((index % 10 * 24) as i32, (index / 10 * 24) as i32, 24, 24),
            Color::from_rgba(0xf7b54aff),
        );
    }
    let mut ppm = b"P6\n240 96\n255\n".to_vec();
    for pixel in surface {
        ppm.extend_from_slice(&pixel.to_be_bytes()[1..]);
    }
    let hash = ppm.into_iter().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    assert_eq!(hash, 16_101_889_786_879_539_597);
}

#[test]
fn shape_coverage() {
    let mut mask = Mask::new(100, 100);
    let mut path = Path::new();
    let area = |mask: &Mask, expected: f64| {
        let measured = mask
            .pixels
            .iter()
            .map(|&v| f64::from(v) / 255.)
            .sum::<f64>();
        assert!(
            (measured - expected).abs() <= 0.005 * expected,
            "{measured} vs {expected}"
        );
    };
    path.circle(42.4, 43.2, 30.);
    mask.fill(&path, FillRule::NonZero);
    area(&mask, 900. * std::f64::consts::PI);
    path.clear();
    for x in [5.2, 25.2] {
        path.rounded_rect(x, 5.25, 40., 30., [0.; 4]);
    }
    mask.fill(&path, FillRule::NonZero);
    area(&mask, 1800.);
    mask.fill(&path, FillRule::EvenOdd);
    area(&mask, 1200.);
    path.clear();
    path.move_to(21.3, 25.7);
    path.line_to(61.3, 55.7);
    mask.stroke(&path, 8., Cap::Butt);
    area(&mask, 400.);
    mask.stroke(&path, 8., Cap::Round);
    area(&mask, 400. + 16. * std::f64::consts::PI);
    path.clear();
    path.move_to(10., 10.);
    path.line_to(50., 50.);
    path.line_to(10., 50.);
    path.line_to(50., 10.);
    mask.fill(&path, FillRule::EvenOdd);
    area(&mask, 800.);
}

#[test]
fn clipped_composition() {
    let mut pixels = [0xff0000ff; 20];
    let mut canvas = Canvas::new(&mut pixels, 3, 4, 5);
    canvas.set_clip(Rect::new(1, 1, 1, 2));
    canvas.blit(&[0x00ff0000, 0xff00ff00], 2, 1, Rect::new(0, 0, 3, 4));
    canvas.hairline(0, 2, 3, false, Color::from_rgba(0xff000080));
    assert_eq!(pixels[6], 0xff00807f);
    assert_eq!(pixels[11], 0xff80403f);
    assert_eq!(pixels.iter().filter(|&&v| v == 0xff0000ff).count(), 18);
}

#[test]
fn rounded_surface_shadow() {
    let mut path = Path::new();
    path.rounded_rect(24., 24., 64., 64., [0., 4., 8., 16.]);
    let mut mask = Mask::new(112, 112);
    mask.fill(&path, FillRule::NonZero);
    let sharp = mask.pixels.clone();
    mask.shadow(&path, 4.);

    let coverage = |pixels: &[u8]| pixels.iter().map(|&alpha| i64::from(alpha)).sum::<i64>();
    assert!((coverage(&sharp) - coverage(&mask.pixels)).abs() < coverage(&sharp) / 200);
    assert_eq!(mask.pixels[56 * 112 + 56], 255);
    assert_eq!(mask.pixels[56 * 112], 0);
    assert!(mask.pixels[56 * 112 + 20] > 0);
    assert!(mask.pixels[24 * 112 + 24] > mask.pixels[87 * 112 + 24]);
}
