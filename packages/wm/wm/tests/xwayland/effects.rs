use super::requests::{client, frame, message, pixel, rect};
use super::*;
use std::io::Write;
use stilra_x11::wm::Atoms;

/// Keeps the default-started panel and wallpaper out of the flow's child count.
macro_rules! off {
    () => {
        "panel = off\nwallpaper = off\n"
    };
}

pub(super) fn config(name: &str) -> &'static str {
    if name == "effects::pixels" {
        concat!(
            off!(),
            "window {\n opacity = 75%\n blur = 2\n}\napp Probe {\n opacity = 25%\n blur = 12\n}\n"
        )
    } else {
        concat!(
            off!(),
            "app Probe {\n global-keys = b\n exclusive-keys = e\n}\n"
        )
    }
}

pub(super) fn color(name: &str) -> u32 {
    if name == "effects::pixels" {
        0x5f5f5f
    } else {
        0x993311
    }
}

#[test]
fn pixels() -> io::Result<()> {
    private("effects::pixels", "none")
}

pub(super) fn run(dir: &Path, pid: u32, d: &mut Driver, w: u32, a: &Atoms) -> io::Result<()> {
    eprintln!("waiting for initial fullscreen frame");
    assert_eq!(pixel(&frame(dir, pid)?, 80, 100), [95; 3]);
    message(d, w, a.state, [0, a.fullscreen, 0, 1, 0])?;
    geometry(d, w, 316, 236)?;
    let mut bg = Session(
        client(dir, "examples/flow-client")
            .args(["0", "patch"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?,
    );
    let mut output = BufReader::new(bg.0.stderr.take().unwrap());
    wait_line(&mut output, "background ready")?;
    writeln!(bg.0.stdin.as_mut().unwrap(), "0 120 320 120 255")?;
    wait_line(&mut output, "patch shown")?;

    for class in ["Probe", "Default"] {
        d.c.change_property(w, a.class, 31, 8, format!("probe\0{class}\0").as_bytes())?;
        d.c.flush()?;
        let mut native = Session(
            client(dir, "examples/flow-client")
                .args(["95", "--app-id", class])
                .stderr(Stdio::piped())
                .spawn()?,
        );
        // Keep stderr open while the client can still report protocol events.
        let mut events = BufReader::new(native.0.stderr.take().unwrap());
        wait_line(&mut events, "entered")?;
        geometry(d, w, 156, 236)?;
        eprintln!("waiting for {class} tiled frame");
        let f = frame(dir, pid)?;

        for y in 50..190 {
            assert_eq!(pixel(&f, 80, y), pixel(&f, 240, y), "{class} y={y}");
        }

        let dark = pixel(&f, 80, 50)[0];
        assert!(
            if class == "Probe" {
                dark < 45
            } else {
                dark > 45 && dark < 95
            },
            "{class} {dark}"
        );
        assert!(pixel(&f, 80, 119)[0] > dark);

        if class == "Probe" {
            d.c.change_property(w, a.class, 31, 8, b"probe\0Default\0")?;
            // Round trips through the WM order its asynchronous GetProperty reply.
            let fence = |d: &mut Driver| {
                d.c.configure_window(w, 4, &[1])?;
                eprintln!("waiting for ConfigureNotify after WM_CLASS change");
                rect(d, w)
            };

            fence(d)?;
            let (left, _, width, _) = fence(d)?;
            let x_center = left as usize + usize::from(width) / 2;
            let native_center = (x_center + 160) % 320;
            eprintln!("waiting for frame after changing WM_CLASS to Default");
            let changed = frame(dir, pid)?;
            assert_eq!(
                pixel(&changed, native_center, 50),
                pixel(&f, native_center, 50)
            );
            assert!(pixel(&changed, x_center, 50)[0] > dark);
        }

        drop(native);
        drop(events);
        geometry(d, w, 316, 236)?;
    }

    Ok(())
}
