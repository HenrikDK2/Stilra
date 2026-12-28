use super::*;

const SCALES: [Scale; 4] = [
    Scale::ONE,
    Scale::from_units(150),
    Scale::from_units(161),
    Scale::from_units(240),
];

/// The buffer of a view with a rounded-up size.
fn padded(logical: Size, scale: Scale) -> Size {
    let ceil = |side: u32| (side * scale.units()).div_ceil(120);

    Size::new(ceil(logical.width), ceil(logical.height))
}

#[test]
fn bands_cover_each_buffer_pixel_once() {
    for (width, height) in [(1, 1), (384, 160), (921, 687), (2536, 1376), (3001, 65)] {
        for scale in SCALES {
            let logical = Size::new(width, height);
            let physical = padded(logical, scale);
            let full = Rect::new(-5, -5, width as i32 + 10, height as i32 + 10);
            let mut end = 0;

            for band in cut(full, logical, physical, scale) {
                let area = band.physical;
                assert_eq!((area.x, area.y), (0, end), "{logical:?} {scale:?}");
                assert_eq!(area.width, physical.width as i32);
                assert!(area.height > 0);
                end = area.bottom();
            }

            assert_eq!(end, physical.height as i32);
        }
    }

    let small = cut(
        Rect::new(10, 20, 30, 40),
        Size::new(384, 160),
        Size::new(384, 160),
        Scale::ONE,
    );
    let area = Rect::new(10, 20, 30, 40);
    let whole = Band {
        logical: area,
        physical: area,
    };
    assert_eq!(small.collect::<Vec<_>>(), [whole]);
}

#[test]
fn a_buffer_lacks_all_changes_since_its_last_frame() {
    let size = Size::new(100, 50);
    let mut first = Damage::default();
    first.add(Rect::new(1, 1, 2, 2));
    let mut shown = Shown::default();
    shown.change(Some(first), size);
    assert!(shown.stale.is_none(), "never painted");

    shown.stale = Some(Damage::default());
    let mut multi = Damage::default();
    multi.add(Rect::new(1, 1, 2, 2));
    multi.add(Rect::new(40, 1, 2, 2));
    shown.change(Some(multi), size);
    let stale = shown.stale.as_ref().unwrap();
    assert_eq!(
        stale.rects(),
        [Rect::new(1, 1, 2, 2), Rect::new(40, 1, 2, 2)]
    );

    shown.change(None, size);
    let stale = shown.stale.as_ref().unwrap();
    assert_eq!(stale.rects(), [Rect::new(0, 0, 100, 50)]);
}

#[test]
fn padded_edge_damage_covers_every_written_pixel() {
    let logical = Size::new(921, 689);
    for scale in SCALES {
        let physical = padded(logical, scale);
        let edge = Rect::new(812, 608, 109, 81);
        let crate::wl::SurfaceDamage::Buffer {
            x,
            y,
            width,
            height,
        } = super::super::damage::surface_damage(edge, logical, physical, scale)
        else {
            panic!()
        };

        let damage = Rect::new(x, y, width, height);
        for band in cut(edge, logical, physical, scale) {
            assert_eq!(damage.intersection(band.physical), band.physical);
        }
        assert_eq!(
            (damage.right(), damage.bottom()),
            (physical.width as i32, physical.height as i32)
        );
    }
}
