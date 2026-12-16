use super::*;

const MS: u64 = 1_000_000;

fn card(y: i32) -> Rect {
    Rect::new(0, y, 300, 80)
}

fn live(ids: &[u32]) -> Vec<(u32, Rect, ())> {
    ids.iter()
        .enumerate()
        .map(|(row, id)| (*id, card(row as i32 * 90), ()))
        .collect()
}

fn pose(motion: &Motion<()>, now: u64, id: u32) -> (i32, u8, i32) {
    let poses = motion.poses(now);
    let pose = poses.iter().find(|pose| pose.id == id).unwrap();
    (pose.dx, pose.alpha, pose.area.y)
}

#[test]
fn enter_slides_and_fades_then_settles_and_stops() {
    let mut motion = Motion::with(Edge::Right, 1_000_000_000);
    motion.sync(0, live(&[1]));
    assert_eq!(pose(&motion, 0, 1), (SLIDE, 0, 0));

    let (dx, alpha, _) = pose(&motion, 60 * MS, 1);
    assert!(dx > 0 && dx < SLIDE);
    // Position leads opacity: the card glides in, then materialises as it lands.
    assert!(alpha > 0 && alpha < 255);
    assert!(f32::from(alpha) / 255.0 < 1.0 - dx as f32 / SLIDE as f32);
    assert!(motion.active(60 * MS));
    assert!(motion.active(239 * MS));
    assert!(!motion.active(240 * MS));
    assert_eq!(pose(&motion, 240 * MS, 1), (0, 255, 0));
}

#[test]
fn motion_never_overshoots() {
    let mut motion = Motion::with(Edge::Left, 1_000_000_000);
    motion.sync(0, live(&[1]));
    let mut last = 0;
    for ms in (0..=300).step_by(5) {
        let (dx, alpha, _) = pose(&motion, ms * MS, 1);
        assert!((-SLIDE..=0).contains(&dx), "{ms}ms dx {dx}");
        assert!(alpha >= last, "{ms}ms alpha {alpha}");
        last = alpha;
    }
    assert_eq!(last, 255);
}

#[test]
fn neighbours_glide_after_a_short_lag_and_card_exits() {
    let mut motion = Motion::with(Edge::Right, 1_000_000_000);
    motion.sync(0, live(&[1, 2]));
    let done = 1_000 * MS;
    assert!(!motion.active(done));

    motion.sync(done, live(&[2]));
    // Card 2 holds for the lag, then glides from 90 up to 0 without jumping.
    assert_eq!(pose(&motion, done, 2).2, 90);
    assert_eq!(pose(&motion, done + 20 * MS, 2).2, 90);
    let mid = pose(&motion, done + 120 * MS, 2).2;
    assert!(mid > 0 && mid < 90);
    assert_eq!(pose(&motion, done + 300 * MS, 2).2, 0);

    let poses = motion.poses(done + 60 * MS);
    let gone = poses.iter().find(|pose| pose.id == 1).unwrap();
    assert!(gone.leaving && gone.alpha < 255 && gone.dx > 0 && gone.dx <= 24);
    drop(poses);

    motion.sync(done + 400 * MS, live(&[2]));
    assert_eq!(motion.poses(done + 400 * MS).len(), 1);
    assert!(!motion.active(done + 400 * MS));
}

#[test]
fn reduced_motion_is_instant_and_never_active() {
    let mut motion = Motion::with(Edge::Right, 0);
    motion.sync(5, live(&[1, 2]));
    assert!(!motion.active(5));
    assert_eq!(pose(&motion, 5, 1), (0, 255, 0));
    motion.sync(6, live(&[2]));
    assert!(!motion.active(6));
    assert_eq!(motion.poses(6).len(), 1);
    assert_eq!(pose(&motion, 6, 2), (0, 255, 0));
}

#[test]
fn interrupted_reflow_continues_from_the_current_position() {
    let mut motion = Motion::with(Edge::Right, 1_000_000_000);
    motion.sync(0, live(&[1, 2, 3]));
    let t = 1_000 * MS;
    motion.sync(t, live(&[2, 3]));
    let mid = t + 150 * MS;
    let before = pose(&motion, mid, 3).2;
    motion.sync(mid, live(&[3]));
    assert_eq!(pose(&motion, mid, 3).2, before);
}

#[test]
fn arrivals_push_neighbours_at_once() {
    let mut motion = Motion::with(Edge::Right, 1_000_000_000);
    motion.sync(0, live(&[1]));
    let t = 1_000 * MS;
    motion.sync(t, vec![(2, card(0), ()), (1, card(90), ())]);
    assert!(pose(&motion, t + 20 * MS, 1).2 > 0);
    assert_eq!(pose(&motion, t + 400 * MS, 1).2, 90);
    assert!(!motion.active(t + 400 * MS));
}

#[test]
fn a_pushing_card_waits_for_its_slot_to_clear() {
    let mut motion = Motion::with(Edge::Right, 1_000_000_000);
    motion.sync(0, live(&[1]));
    let t = 1_000 * MS;
    motion.sync(t, vec![(2, card(0), ()), (1, card(90), ())]);
    // Invisible and parked off to the side while the old card moves away.
    assert_eq!(pose(&motion, t + 50 * MS, 2).1, 0);
    assert!(pose(&motion, t + 50 * MS, 1).2 > 45);
    assert!(pose(&motion, t + 200 * MS, 2).1 > 0);
    assert!(motion.active(t + 299 * MS));
    assert!(!motion.active(t + 300 * MS));
    assert_eq!(pose(&motion, t + 300 * MS, 2), (0, 255, 0));
}

#[test]
fn fade_pixel_matches_the_per_channel_rounding_for_every_alpha_and_value() {
    let reference = |pixel: u32, alpha: u32| {
        (0..4).fold(0, |out, i| {
            out | ((((pixel >> (8 * i)) & 255) * alpha + 127) / 255) << (8 * i)
        })
    };

    for alpha in 0..=255_u8 {
        for value in 0..=255_u32 {
            let pixel = (value * 0x0101_0101) ^ (value << 13);

            assert_eq!(
                stilra_sys_pixels::fade::fade_pixel(pixel, alpha),
                reference(pixel, u32::from(alpha)),
                "pixel {pixel:#010x} alpha {alpha}"
            );
        }
    }
}
