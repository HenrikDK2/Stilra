use super::*;
use stilra_wlclient::Scale;

fn submitted(changes: &Damage, full: Rect, scale: Scale) -> Vec<Rect> {
    regions(changes, full, scale)
        .map(|damage| match damage {
            SurfaceDamage::Buffer {
                x,
                y,
                width,
                height,
            } => Rect::new(x, y, width, height),
            _ => panic!("expected buffer coordinates"),
        })
        .collect()
}

#[test]
fn separate_changes_stay_sparse_and_clipped() {
    let full = Rect::new(0, 0, 1920, 1080);
    let mut changes = Damage::default();
    changes.add(Rect::new(-1, -1, 17, 17));
    changes.add(Rect::new(1904, 1064, 19, 19));
    changes.add(Rect::new(1928, 3, 5, 5));

    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let expected = [Rect::new(0, 0, 16, 16), Rect::new(1904, 1064, 16, 16)];
        assert_eq!(
            submitted(&changes, full, scale),
            expected.map(|r| r.scaled(scale))
        );
    }
}

#[test]
fn fragmented_changes_remain_bounded_and_cover_every_pixel() {
    let full = Rect::new(0, 0, 240, 32);
    let mut changes = Damage::default();
    let dots = (0..60).map(|i| Rect::new(i * 4, 10, 1, 1));
    for dot in dots.clone() {
        changes.add(dot);
    }
    let regions = submitted(&changes, full, Scale::ONE);
    assert!(regions.len() <= 8);
    for dot in dots {
        assert!(regions.iter().any(|r| r.intersection(dot) == dot));
    }
    changes.add(full);
    assert_eq!(submitted(&changes, full, Scale::ONE), [full]);
}
