use super::ScrollWindow;

const FRAME: u64 = 8_000_000;

fn settle(window: &mut ScrollWindow) -> Vec<i32> {
    let mut trace = vec![window.offset()];
    let mut now = window.clock();

    loop {
        now += FRAME;
        let (_, more) = window.tick(now);
        trace.push(window.offset());

        if !more {
            return trace;
        }

        assert!(trace.len() < 400, "scroll never settled");
    }
}

#[test]
fn reveal_glides_monotonically_to_row_boundary() {
    let mut window = ScrollWindow::new(30, 6, 40);
    window.reveal(10, 0);
    let trace = settle(&mut window);

    assert!(trace.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(window.offset(), 150);
    assert!(trace.len() > 3, "animated, not a jump: {trace:?}");
}

#[test]
fn clamps_at_the_ends_and_idles() {
    let mut window = ScrollWindow::new(30, 6, 10);
    window.reveal(9, 0);
    settle(&mut window);
    assert_eq!(window.offset(), window.max());
    window.reveal(0, window.clock());
    settle(&mut window);
    assert_eq!(window.offset(), 0);
    assert!(!window.animating());
    assert_eq!(window.tick(window.clock() + FRAME), (false, false));
}

#[test]
fn reduced_motion_jumps() {
    let mut window = ScrollWindow::new(30, 6, 40);
    window.set_animate(false);
    window.reveal(20, 0);
    assert_eq!(window.offset(), 15 * 30);
    assert!(!window.animating());
}

#[test]
fn rows_follow_the_pixel_offset() {
    let mut window = ScrollWindow::new(30, 6, 40);
    window.set_animate(false);
    window.reveal(8, 0);
    let offset = window.offset();
    assert_eq!(window.row_top(window.first()), -(offset % 30));
    assert_eq!(window.row_at(0), Some(window.first()));
    assert_eq!(window.row_at(6 * 30), None);
    assert!(window.visible().len() <= 7);
}

#[test]
fn pixel_viewports_match_hit_rows_at_every_offset_and_reveal_the_last_row() {
    for height in [17, 30, 31, 59, 60, 61] {
        let mut window = ScrollWindow::with_height(30, height, 8);
        window.set_animate(false);
        for offset in 0..=window.max() {
            window.feed(|s| s.jump(f64::from(offset)));
            let first = window.row_at(0).unwrap();
            let last = window.row_at(height - 1).unwrap();
            assert_eq!(window.visible(), first..last + 1);
            assert_eq!(window.row_at(height), None);
        }
        window.jump_to_row(0);
        window.reveal(7, 0);
        assert_eq!(window.offset(), 240 - height);
        assert_eq!(window.row_top(7) + 30, height);
        window.reveal(0, 0);
        assert_eq!(window.offset(), 0);
    }
}

#[test]
fn revealing_oversized_row_stays_at_nearest_edge() {
    let mut window = ScrollWindow::with_height(24, 10, 4);
    window.set_animate(false);
    for _ in 0..2 {
        window.reveal(1, 0);
        assert_eq!(window.offset(), 38);
    }
}
