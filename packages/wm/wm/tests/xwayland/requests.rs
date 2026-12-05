use super::*;
use stilra_x11::wm::Atoms;

#[test]
fn title_drag() -> io::Result<()> {
    private("requests::title_drag", "none")
}

pub(super) fn client(dir: &Path, bin: &str) -> Command {
    let mut cmd = Command::new(dir.join("bin").join(bin));
    cmd.env("XDG_RUNTIME_DIR", dir)
        .env("WAYLAND_DISPLAY", "private")
        .env_remove("WAYLAND_SOCKET");

    cmd
}

pub(super) fn frame(dir: &Path, pid: u32) -> io::Result<Vec<u8>> {
    frame_at_width(dir, pid, 320)
}

pub(super) fn frame_at_width(dir: &Path, pid: u32, width: usize) -> io::Result<Vec<u8>> {
    let dump = Command::new("python3")
        .args(["-B", "-c", "import sys, os\nfrom session_io import dump_frame\nsys.stdout.buffer.write(dump_frame(os.pidfd_open(int(sys.argv[1])), sys.argv[2]))"])
        .arg(pid.to_string()).arg(dir.join("frame"))
        .env("PYTHONPATH", dir.join("scripts/flows")).output()?;
    assert!(dump.status.success());

    Ok(dump
        .stdout
        .strip_prefix(format!("P6\n{width} 240\n255\n").as_bytes())
        .unwrap()
        .into())
}

pub(super) fn pixel(frame: &[u8], x: usize, y: usize) -> &[u8] {
    &frame[(320 * y + x) * 3..(320 * y + x) * 3 + 3]
}

pub(super) fn message(d: &mut Driver, w: u32, kind: u32, data: [u32; 5]) -> io::Result<()> {
    let root = d.c.setup().unwrap().screens[0].root;
    d.c.client_message(root, stilra_x11::ROOT_EVENTS, w, kind, data)?;

    d.c.flush()
}

pub(super) fn rect(d: &mut Driver, w: u32) -> io::Result<(i16, i16, u16, u16)> {
    loop {
        if let Event::Configure {
            window,
            geometry: g,
            ..
        } = d.event()?
            && window == w
        {
            return Ok((g.x, g.y, g.width, g.height));
        }
    }
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
pub(super) fn run(dir: &Path, pid: u32, d: &mut Driver, w: u32, a: &Atoms) -> io::Result<()> {
    message(d, w, a.state, [0, a.fullscreen, 0, 1, 0])?;
    geometry(d, w, 316, 236)?;
    let (moveresize, horz, vert) = (a.moveresize, a.max_horz, a.max_vert);
    let root = d.c.setup().unwrap().screens[0].root;
    let seq = a.read(&mut d.c, root, a.supported)?;
    let supported = d.reply(seq, |r| {
        Ok(r.property()?.words().unwrap().collect::<Vec<_>>())
    })?;
    assert!(
        [moveresize, horz, vert]
            .iter()
            .all(|atom| supported.contains(atom))
    );
    let pointer = |args: &[&str]| -> io::Result<()> {
        assert!(
            client(dir, "wm-bench")
                .arg("pointer")
                .args(args)
                .stdout(Stdio::null())
                .status()?
                .success()
        );
        Ok(())
    };

    pointer(&["move", "140", "100"])?;
    pointer(&["button", "left", "down"])?;
    message(d, w, moveresize, [140, 100, 8, 1, 1])?;
    let (x, y, width, height) = rect(d, w)?;
    pointer(&["move", "200", "150"])?;
    assert_eq!(rect(d, w)?, (x + 60, y + 50, width, height));
    let f = frame(dir, pid)?;
    let left = (x + 60) as usize;
    assert_eq!(
        pixel(&f, left + 2, (y + 52) as usize),
        [0x99, 0x33, 0x11],
        "old rect {x} {y} {width} {height}"
    );
    assert_ne!(pixel(&f, left - 1, (y + 52) as usize), [0x99, 0x33, 0x11]);
    pointer(&["button", "left", "up"])?;
    pointer(&["button", "left", "down"])?;
    message(d, w, moveresize, [200, 150, 0, 1, 1])?;
    // A denied configure request orders the preceding client message.
    d.c.configure_window(w, 4, &[1])?;
    rect(d, w)?;
    pointer(&["move", "210", "160"])?;
    let resized = (x + 70, y + 60, width - 10, height - 10);
    assert_eq!(rect(d, w)?, resized);
    message(d, w, moveresize, [0, 0, 11, 0, 1])?;
    d.c.configure_window(w, 4, &[1])?;
    rect(d, w)?;
    pointer(&["move", "215", "170"])?;
    d.c.configure_window(w, 4, &[1])?;
    assert_eq!(rect(d, w)?, resized);
    pointer(&["button", "left", "up"])?;
    let max_state = |d: &mut Driver, expected| -> io::Result<()> {
        let seq = a.read(&mut d.c, w, a.state)?;
        let state = d.reply(seq, |r| {
            Ok(r.property()?.words().unwrap().collect::<Vec<_>>())
        })?;

        for atom in [vert, horz] {
            assert_eq!(state.contains(&atom), expected);
        }

        Ok(())
    };

    message(d, w, a.state, [1, vert, horz, 1, 0])?;
    geometry(d, w, 316, 236)?;
    max_state(d, true)?;
    message(d, w, a.state, [0, horz, vert, 1, 0])?;
    assert_eq!(rect(d, w)?, resized);
    max_state(d, false)?;

    Ok(())
}

pub(super) fn trace(dir: &Path) -> io::Result<()> {
    let trace = fs::read_to_string(dir.join("trace"))?;
    let floats: Vec<_> = trace
        .lines()
        .filter_map(|line| line.split_once(" float ").map(|(_, value)| value))
        .collect();
    assert_eq!(floats.len(), 3);
    assert_eq!(floats[0], floats[2]);
    assert_eq!(
        floats[1],
        floats[0].strip_suffix('1').unwrap().to_owned() + "0"
    );

    Ok(())
}
