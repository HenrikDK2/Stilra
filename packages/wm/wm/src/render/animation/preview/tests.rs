use super::*;
use crate::render::tile_preview::{Colors, paint_zone};
use wm_core::config::Curve;

const A: Rect = Rect {
    x: 100,
    y: 100,
    w: 400,
    h: 300,
};

const B: Rect = Rect {
    x: 600,
    y: 100,
    w: 200,
    h: 300,
};

fn clock(start: u64) -> Option<Clock> {
    Some(Clock {
        start,
        duration: 180_000_000,
        curve: Curve::EaseOut,
    })
}

fn settled(rect: Rect) -> Preview {
    let mut p = Preview::default();
    p.retarget(Some((rect, 10)), None, None);

    p
}

#[test]
fn zone_change_morphs_without_jump() {
    let mut p = settled(A);
    p.retarget(Some((B, 10)), None, clock(0));
    let dist = (B.x - A.x) as f32;
    let mut last = p.shown.unwrap().rect.x;
    assert_eq!(last, A.x);

    for ms in (8..=180).step_by(8) {
        p.step(ms * 1_000_000);
        let x = p.shown.unwrap().rect.x;
        assert!(x >= last && x <= B.x);
        assert!((x - last) as f32 <= dist * 0.5, "jump {last}->{x}");
        last = x;
    }

    assert!(p.active());
    p.step(180_000_000);
    assert_eq!(p.shown.unwrap().rect, B);
    assert!(!p.active());
}

#[test]
fn retarget_mid_flight_continues_from_shown() {
    let mut p = settled(A);
    p.retarget(Some((B, 10)), None, clock(0));
    p.step(60_000_000);
    let mid = p.shown.unwrap();
    assert!(mid.rect.x > A.x && mid.rect.x < B.x);
    p.retarget(Some((A, 10)), None, clock(60_000_000));
    assert_eq!(p.shown.unwrap().rect, mid.rect);
}

#[test]
fn reduced_motion_is_instant() {
    let mut p = Preview::default();
    p.retarget(Some((A, 10)), Some(B), None);
    assert_eq!(
        p.shown.unwrap(),
        Zone {
            rect: A,
            alpha: 100,
            radius: 10
        }
    );
    assert!(!p.active());
    p.retarget(Some((B, 10)), None, None);
    assert_eq!(p.shown.unwrap().rect, B);
    p.retarget(None, None, None);
    assert!(p.shown.is_none());
}

#[test]
fn appear_fades_and_scales_from_origin() {
    let mut p = Preview::default();
    p.retarget(Some((A, 10)), Some(B), clock(0));
    let first = p.shown.unwrap();
    assert_eq!((first.rect, first.alpha), (B, 0));
    p.step(60_000_000);
    let mid = p.shown.unwrap();
    assert!(mid.alpha > 0 && mid.alpha < 100);
    p.step(500_000_000);
    assert_eq!(
        p.shown.unwrap(),
        Zone {
            rect: A,
            alpha: 100,
            radius: 10
        }
    );
}

#[test]
fn cancel_fades_out_then_hides() {
    let mut p = settled(A);
    p.retarget(None, None, clock(0));
    p.step(60_000_000);
    let mid = p.shown.unwrap();
    assert_eq!(mid.rect, A);
    assert!(mid.alpha > 0 && mid.alpha < 100);
    p.step(500_000_000);
    assert!(p.shown.is_none() && !p.active());
}

#[test]
fn damage_is_old_and_new_union_and_stops_when_settled() {
    let mut p = settled(A);
    let hull = |r: Rect| {
        r.x >= A.x.min(B.x)
            && r.y >= A.y
            && r.x + r.w <= (A.x + A.w).max(B.x + B.w)
            && r.y + r.h <= A.y + A.h
    };

    let first = p.retarget(Some((B, 10)), None, clock(0));
    assert_eq!(first, [Some(A), Some(A)]);
    let mut frames = 0;

    while p.active() {
        frames += 1;
        let before = p.shown.unwrap().rect;
        let damage = p.step(frames * 16_000_000);
        assert!(damage.iter().flatten().all(|r| hull(*r)));
        assert_eq!(damage, [Some(before), p.shown.map(|z| z.rect)]);
        assert!(frames < 40);
    }

    assert_eq!(p.step(10_000_000_000), [None, None]);
}

#[test]
fn colors_default_to_panel_glass_and_honor_override() {
    let theme = stilra_config::Theme::default();
    let glass = [
        theme.glass.red,
        theme.glass.green,
        theme.glass.blue,
        theme.glass.alpha,
    ];
    assert_eq!(Colors::of(&theme).fill, glass);

    let theme = stilra_config::Theme::parse("theme {\n tile-preview = #11223344\n}\n", "test");
    assert_eq!(Colors::of(&theme).fill, [0x11, 0x22, 0x33, 0x44]);

    let theme = stilra_config::Theme::parse("theme {\n glass = #01020380\n}\n", "test");
    assert_eq!(Colors::of(&theme).fill, [1, 2, 3, 0x80]);
}

#[test]
fn shape_stays_inside_rounded_rect_and_never_overlaps() {
    let rect = Rect::new(5, 7, 60, 40);
    let clip = Rect::new(0, 0, 100, 100);
    let mut seen = vec![0u8; 100 * 100];
    let zone = Zone {
        rect,
        alpha: 100,
        radius: 12,
    };

    let colors = Colors::of(&stilra_config::Theme::default());
    let _ = paint_zone::<()>(zone, colors, clip, |r, color| {
        assert!(color[3] > 0);

        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                seen[(y * 100 + x) as usize] += 1;
            }
        }

        Ok(())
    });
    assert!(seen.iter().all(|&n| n <= 1));
    assert_eq!(seen[(20 * 100 + 5) as usize], 1);
    assert_eq!(seen[(7 * 100 + 5) as usize], 0, "corner pixel cut");
    assert_eq!(seen[(30 * 100 + 70) as usize], 0);
    let area = seen.iter().filter(|&&n| n == 1).count() as i32;
    assert!(area < rect.w * rect.h && area > rect.w * rect.h * 9 / 10);
}
