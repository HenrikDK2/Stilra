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
