//! X11 clients at output scale 2: native pixels, upscaled logical units,
//! pointer coordinates and floating windows that hug their frame extents.

use super::requests::{client, frame, frame_at_width, message, pixel};
use super::*;
use wm_x11::wm::Atoms;

/// Output scale 2 on the 320x240 test output, tiles without gaps.
pub(super) fn config(name: &str) -> Option<&'static str> {
    match name {
        "scale::native" => Some(concat!(
            "panel = off\nwallpaper = off\n",
            "output {\n scale = 2\n xwayland-scale = native\n}\n"
        )),
        "scale::upscale" => Some(concat!(
            "panel = off\nwallpaper = off\n",
            "output {\n scale = 2\n xwayland-scale = upscale\n}\n"
        )),
        _ => None,
    }
}

/// Window sizes the X client sees: tiled with borders, then fullscreen.
/// Borders are 2 logical px, so 4 physical px at scale 2.
pub(super) fn sizes(name: &str) -> ((u16, u16), (u16, u16)) {
    match name {
        "scale::native" => ((312, 232), (320, 240)),
        "scale::upscale" => ((156, 116), (160, 120)),
        _ => ((316, 236), (320, 240)),
    }
}

#[test]
fn native() -> io::Result<()> {
    private("scale::native", "none")
}

#[test]
fn upscale() -> io::Result<()> {
    private("scale::upscale", "none")
}

pub(super) fn run(
    dir: &Path,
    pid: u32,
    driver: &mut Driver,
    window_id: u32,
    atoms: &Atoms,
    name: &str,
) -> io::Result<()> {
    let native = name == "scale::native";
    let screen = &driver.c.setup().unwrap().screens[0];

    // The X root covers the whole canvas. Upscale runs on two 320x240 heads.
    let root_size = if native { (320, 240) } else { (320, 120) };
    assert_eq!((screen.width, screen.height), root_size);

    // Text size hint: 96 dpi times the scale for native clients.
    let root = screen.root;
    let seq = atoms.read(&mut driver.c, root, 23)?;
    let resources = driver.reply(seq, |r| {
        Ok(String::from_utf8_lossy(r.property()?.data).into_owned())
    })?;
    assert_eq!(
        resources,
        if native {
            "Xft.dpi:\t192\n"
        } else {
            "Xft.dpi:\t96\n"
        }
    );

    message(
        driver,
        window_id,
        atoms.state,
        [0, atoms.fullscreen, 0, 1, 0],
    )?;
    geometry(driver, window_id, sizes(name).0.0, sizes(name).0.1)?;

    // A click at output pixel (100, 60) lands at the same spot of the window
    // in X units: tile at 4 physical px, so 96 x 56 native, 48 x 28 upscaled.
    let click = |args: &[&str]| -> io::Result<()> {
        assert!(
            client(dir, "wm-bench")
                .env("WM_BENCH_SIZE", if native { "320x240" } else { "640x240" })
                .arg("pointer")
                .args(args)
                .stdout(Stdio::null())
                .status()?
                .success()
        );

        Ok(())
    };

    click(&["move", "100", "60"])?;
    click(&["button", "left", "down"])?;

    let spot = loop {
        if let Event::Button {
            window,
            pressed: true,
            x,
            y,
            ..
        } = driver.event()?
            && window == window_id
        {
            break (x, y);
        }
    };

    click(&["button", "left", "up"])?;
    assert_eq!(spot, if native { (96, 56) } else { (48, 28) });

    // The tile starts 4 physical px in; its fill is crisp at that edge.
    let width = if native { 320 } else { 640 };
    let shown = frame_at_width(dir, pid, width)?;
    let at = |x| &shown[(width * 100 + x) * 3..][..3];
    assert_eq!(at(4), [0x99, 0x33, 0x11]);
    assert_ne!(at(3), [0x99, 0x33, 0x11]);

    if native {
        hug(dir, pid, driver, atoms)?;
    }

    Ok(())
}

/// A dialog whose 10 px margins are client-drawn shadow: the border hugs the
/// rest, so the tile is the requested size minus the margins, centered.
fn hug(dir: &Path, pid: u32, driver: &mut Driver, atoms: &Atoms) -> io::Result<()> {
    let root = driver.c.setup().unwrap().screens[0].root;
    let dialog = driver.c.allocate_id().unwrap();
    driver.c.create_window(dialog, root)?;
    driver.c.select_input(dialog, (1 << 17) | (1 << 21))?;

    driver.c.change_property(
        dialog,
        atoms.window_type,
        4,
        32,
        &atoms.dialog.to_le_bytes(),
    )?;
    let extents: Vec<u8> = [10u32; 4].iter().flat_map(|e| e.to_le_bytes()).collect();
    driver
        .c
        .change_property(dialog, atoms.gtk_frame_extents, 6, 32, &extents)?;
    driver.c.configure_window(dialog, 15, &[0, 0, 100, 80])?;
    driver.c.background_pixel(dialog, 0x22bb44)?;
    driver.c.map_window(dialog)?;

    loop {
        // Focus moves to the dialog once its tile is placed.
        if matches!(
            driver.event()?,
            Event::Focus { window, entered: true } if window == dialog
        ) {
            break;
        }
    }

    // Tile 80x60 centered at (120, 90): inside is green, the shadow band
    // outside the tile (a 100x80 tile would start at x 110) is not drawn.
    let shown = frame(dir, pid)?;
    assert_eq!(pixel(&shown, 160, 120), [0x22, 0xbb, 0x44]);
    assert_ne!(pixel(&shown, 114, 120), [0x22, 0xbb, 0x44]);
    assert_ne!(pixel(&shown, 160, 86), [0x22, 0xbb, 0x44]);

    Ok(())
}
