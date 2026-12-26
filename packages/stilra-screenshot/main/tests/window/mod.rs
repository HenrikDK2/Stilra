use super::*;
use stilra_journey::{Compositor, panel::click};

/// The blue channel numbers the squares. Include true black in the top left.
fn grid(x: usize, y: usize) -> [u8; 3] {
    let (col, row) = ((x / 60) as u8, (y / 40) as u8);
    [col * 32, row * 32, (row * 8 + col) * 4]
}

#[test]
fn keyboard_window() {
    use stilra_app::{
        Size,
        overlay::Overlay,
        ui::{Rect, Rgba, interact::PointerHit},
    };
    if std::env::var("STILRA_CAPTURE_FIXTURE").as_deref() != Ok("window") {
        return;
    }

    Overlay::dialog("terminal", Size::new(480, 320))
        .movable("Terminal", Rect::default())
        .background(|_| Rgba::new(0x30, 0x40, 0x50, 255))
        .run(
            &mut (),
            |_| (),
            (|_, _, _| {}, |_, _, _, _| PointerHit::Pointer),
            |_| std::ops::ControlFlow::Continue(false),
            |_, brush, _, _| {
                for x in (0..480).step_by(60) {
                    for y in (0..320).step_by(40) {
                        let [r, g, b] = grid(x, y);
                        brush.frame(
                            Rect::new(x as i32, y as i32, 60, 40),
                            0,
                            Rgba::new(r, g, b, 255),
                            None,
                        );
                    }
                }
            },
        )
        .unwrap();
}
pub(super) fn window_capture(journey: &mut Journey, folder: &Path) {
    journey.step("Escape across focus restoration");
    let executable = std::env::current_exe().unwrap();
    journey.launch_env(
        executable.to_str().unwrap(),
        &["--exact", "window::keyboard_window"],
        &[("STILRA_CAPTURE_FIXTURE", "window")],
    );
    journey.until("underlying window", |j| {
        j.windows().len() == 1 && j.focused() == Some(j.windows()[0].id)
    });
    let window = journey.windows().remove(0);
    let exe = env!("CARGO_BIN_EXE_stilra-screenshot");
    escape(journey, exe, window.id);

    let [x, y, w, h] = window.content.unwrap();
    let before = journey.frame();
    journey.step("region containing the numbered window");
    let region = journey.launch(exe, &[]);
    journey.until("region overlay", |j| j.layer("screenshot").is_some());
    journey.pointer_to(FROM.0, FROM.1);
    journey.button(BUTTON_LEFT, true);
    journey.pointer_to(TO.0, TO.1);

    journey.button(BUTTON_LEFT, false);
    journey.key("Ctrl+s");
    journey.until("grid region PNG", |_| exported(folder).is_some());
    assert!(journey.until_exit(region));
    let path = exported(folder).unwrap();
    verify_region(&path, &before);
    std::fs::rename(path, journey.root().join("grid-region.png")).unwrap();

    journey.step("window preview and export");
    assert_eq!((w, h), (480, 320));
    // The test window has been mapped once. Use the same id and generation as Print.
    let id = format!("{:08x}{:016x}", window.id, 1);
    let editor = journey.launch(
        exe,
        &[
            "--window",
            "WM-1",
            &id,
            &x.to_string(),
            &y.to_string(),
            &w.to_string(),
            &h.to_string(),
            "0",
            "0",
        ],
    );
    journey.until("window overlay", |j| j.layer("screenshot").is_some());
    journey.key("Tab");
    journey.key("Tab");
    journey.key("Return");
    let (cx, cy) = (x + w / 2, y + h / 2);
    click(journey, (cx, cy), BUTTON_LEFT);

    journey.pointer_to(10., 10.);
    journey.until_frame("window grid remains selected after moving away", |f| {
        (0..8).all(|n| {
            let (dx, dy) = (30 + 60 * n, 20 + 40 * n);
            f.rgb(x as usize + dx, y as usize + dy) == grid(dx, dy)
        })
    });
    journey.key("Ctrl+s");
    journey.until("window PNG", |_| exported(folder).is_some());
    assert!(journey.until_exit(editor));
    let png = stilra_image::decode(&std::fs::read(exported(folder).unwrap()).unwrap()).unwrap();
    assert_eq!((png.width, png.height), (w as usize, h as usize));
    for (index, &pixel) in png.pixels.iter().enumerate() {
        let [red, green, blue] = grid(index % png.width, index / png.width);
        assert_eq!(
            pixel,
            u32::from_be_bytes([255, red, green, blue]),
            "window pixel {index}"
        );
    }
}

fn escape(journey: &mut Journey, exe: &str, id: u32) {
    let editor = journey.launch(exe, &[]);
    journey.until("exclusive overlay", |j| {
        j.layer("screenshot")
            .is_some_and(|l| Some(l.id) == j.focused())
    });
    let overlay = journey.focused().unwrap();
    journey.start_profile();
    journey.send_key(1, true);
    assert!(journey.until_exit(editor));

    journey.until("focus restored", |j| j.focused() == Some(id));
    journey.send_key(1, false);
    journey.key("Escape");
    journey.advance(std::time::Duration::from_nanos(1));
    let events = journey.stop_profile();
    let keys = events
        .iter()
        .filter(|e| e.name == "key-dispatch")
        .map(|e| e.args[1])
        .collect::<Vec<_>>();
    assert_eq!(keys.len(), 4);
    let deliveries = events
        .iter()
        .filter(|e| e.name == "key-delivery-surface")
        .map(|e| (e.args[0], e.args[1]))
        .collect::<Vec<_>>();
    assert_eq!(
        deliveries,
        [
            (u64::from(overlay), keys[0]),
            (u64::from(id), keys[2]),
            (u64::from(id), keys[3])
        ]
    );

    journey.start_profile();
    let editor = journey.launch(exe, &[]);
    journey.until("focus the second editor", |j| {
        j.layer("screenshot")
            .is_some_and(|l| Some(l.id) == j.focused())
    });
    let focused = journey.focused().unwrap();
    journey.key("Escape");
    assert!(journey.until_exit(editor));
    journey.until("return to client", |j| j.focused() == Some(id));
    journey.advance(std::time::Duration::from_nanos(1));
    let events = journey.stop_profile();
    assert_eq!(
        events.iter().filter(|e| e.name == "key-dispatch").count(),
        2
    );
    let targets = events
        .iter()
        .filter(|e| e.name == "key-delivery-surface")
        .map(|e| e.args[0])
        .collect::<Vec<_>>();
    assert!(!targets.is_empty() && targets.iter().all(|&target| target == u64::from(focused)));
}
