#[path = "xwayland/effects.rs"]
mod effects;
#[path = "xwayland/mixed.rs"]
mod mixed;
#[path = "xwayland/readiness.rs"]
mod readiness;
#[path = "xwayland/requests.rs"]
mod requests;
#[path = "../../wm-x11/examples/support/mod.rs"]
mod support;
use std::{
    env, fs,
    io::{self, BufRead, BufReader},
    os::unix::{fs::DirBuilderExt, net::UnixStream},
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

use support::Driver;
use wm_x11::Event;

struct Session(Child);
impl Drop for Session {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_some() {
            return;
        }

        let _ = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .status();
        let _ = self.0.wait();
    }
}

#[test]
fn lazy_map_and_restart() -> io::Result<()> {
    private("lazy_map_and_restart", "rules")
}

#[test]
fn all_keys() -> io::Result<()> {
    private("all_keys", "all")
}

#[test]
fn no_keys() -> io::Result<()> {
    private("no_keys", "none")
}

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "quality backlog: simplify branches"
)]
fn private(name: &str, mode: &str) -> io::Result<()> {
    if !env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .any(|p| p.join("Xwayland").is_file())
    {
        eprintln!("skipped {name}: Xwayland missing from PATH");
        return Ok(());
    }

    let Some(dir) = env::var_os("WM_PRIVATE_XFLOW") else {
        let dir = env::temp_dir().join(format!("wm-xwayland-{name}-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        fs::create_dir(dir.join("bin"))?;
        fs::create_dir(dir.join("scripts"))?;
        let mount = r#"exec 7<"$1" 8<"$3" 9<"$4"
mount --make-rprivate /
mount --bind "$WM_PRIVATE_XFLOW" /tmp
mount --bind /proc/self/fd/8 /tmp/bin
mount --bind /proc/self/fd/9 /tmp/scripts
export WM_PRIVATE_XFLOW=/tmp
exec /proc/self/fd/7 --exact "$2" --nocapture"#;
        let result = Command::new("timeout")
            .args([
                "12",
                "unshare",
                "--user",
                "--map-root-user",
                "--mount",
                "--net",
                "--pid",
                "--mount-proc",
                "--fork",
                "--kill-child",
                "sh",
                "-ec",
                mount,
                "test",
            ])
            .arg(env::current_exe()?)
            .arg(name)
            .arg(Path::new(env!("CARGO_BIN_EXE_wm")).parent().unwrap())
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts/flows"))
            .env("WM_PRIVATE_XFLOW", &dir)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output();
        fs::remove_dir_all(dir)?;
        let result = result?;
        assert!(
            result.status.success(),
            "{} {}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        );
        return Ok(());
    };

    let dir = Path::new(&dir);
    fs::write(dir.join("config"), effects::config(name))?;
    let mut command = Command::new(dir.join("bin/wm"));
    let barrier = (mode == "all")
        .then(|| readiness::bind(dir, &mut command))
        .transpose()?;
    let mut wm = Session(
        command
            .args([
                "--xwayland",
                if mode == "all" { "on" } else { "lazy" },
                "--xwayland-keys",
                mode,
                "--socket",
                "private",
                "--size",
                "320x240",
                "--trace",
            ])
            .arg(dir.join("trace"))
            .arg("--dump")
            .arg(dir.join("frame"))
            .arg("--config")
            .arg(dir.join("config"))
            .env("XDG_RUNTIME_DIR", dir)
            // No wm-portal: the flow counts wm's children.
            .env("WM_PORTAL", "")
            .env("WM_TEST_SHARE_DIRECT", "allow")
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let mut line = String::new();
    BufReader::new(wm.0.stdout.take().unwrap()).read_line(&mut line)?;
    assert_eq!(line, "private\n");
    let pid = wm.0.id();
    let children = format!("/proc/{pid}/task/{pid}/children");
    assert_eq!(
        fs::read_to_string(&children)?.trim().is_empty(),
        mode != "all"
    );
    let mut ready = barrier
        .map(|listener| listener.accept().map(|(fd, _)| fd))
        .transpose()?;
    let path = fs::read_dir(dir.join(".X11-unix"))?.next().unwrap()?.path();
    let file = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "auth"))
        .unwrap();
    let authority = fs::read(&file)?;
    let cookie = &authority[authority.len() - 16..];

    for generation in if mode == "rules" { 0..2 } else { 1..2 } {
        let stream = UnixStream::connect(&path)?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        let mut d = Driver::new(stream, Some(cookie))?;
        let root = d.c.setup().unwrap().screens[0].root;
        let atoms = d.atoms()?;
        let w = d.c.allocate_id().unwrap();
        d.c.create_window(w, root)?;
        d.c.select_input(w, (1 << 17) | (1 << 21) | 15)?;
        d.c.change_property(w, atoms.class, 31, 8, b"probe\0Probe\0")?;

        let protocols = if mode == "rules" {
            vec![atoms.delete, atoms.take_focus]
        } else {
            vec![atoms.take_focus]
        };
        let protocols: Vec<_> = protocols.iter().flat_map(|id| id.to_le_bytes()).collect();
        d.c.change_property(w, atoms.protocols, 4, 32, &protocols)?;
        d.c.configure_window(w, 12, &[40, 30])?;
        d.c.background_pixel(w, effects::color(name))?;
        d.c.map_window(w)?;

        loop {
            if matches!(d.event()?,Event::Map {window,..} if window==w) {
                break;
            }
        }

        d.c.clear_window(w)?;
        geometry(&mut d, w, 316, 236)?;
        let seq = d.c.get_input_focus()?;
        assert_eq!(d.reply(seq, |r| Ok(r.id()))?, w);

        loop {
            if matches!(d.event()?,Event::ClientMessage{window,kind,data,..} if window==w && kind==atoms.protocols && data[0]==atoms.take_focus)
            {
                break;
            }
        }

        let seq = atoms.read(&mut d.c, root, atoms.active)?;
        assert_eq!(
            d.reply(seq, |r| Ok(r.property()?.words().unwrap().next()))?,
            Some(w)
        );
        d.c.client_message(
            root,
            wm_x11::ROOT_EVENTS,
            w,
            atoms.state,
            [1, atoms.fullscreen, 0, 1, 0],
        )?;
        geometry(&mut d, w, 320, 240)?;

        if let Some(fd) = ready.as_mut() {
            use std::io::{Read, Write};
            fd.write_all(b"!")?;
            let mut ack = [0];
            fd.read_exact(&mut ack)?;
            assert_eq!(ack, [b'!']);
        }

        if name == "effects::pixels" {
            return effects::run(dir, pid, &mut d, w, &atoms);
        }

        if name == "requests::title_drag" {
            requests::run(dir, pid, &mut d, w, &atoms)?;
            drop(wm);
            return requests::trace(dir);
        }

        if generation == 1 {
            mixed::interactions(dir, pid, &mut d, root, w, &atoms, mode)?;
        }

        if generation == 0 {
            let child = fs::read_to_string(&children)?;
            assert!(
                Command::new("kill")
                    .args(["-KILL", child.trim()])
                    .status()?
                    .success()
            );

            // EOF synchronizes with the old server closing all client connections.
            loop {
                match d.event() {
                    Ok(_) => {}
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset
                        ) =>
                    {
                        break;
                    }

                    Err(e) => return Err(e),
                }
            }
        }
    }

    drop(wm);
    assert!(!path.exists());
    assert!(
        !dir.join(format!(
            ".{}-lock",
            path.file_name().unwrap().to_string_lossy()
        ))
        .exists()
    );
    assert!(!file.exists());
    let trace = fs::read_to_string(dir.join("trace"))?;
    assert_eq!(
        trace.lines().filter(|l| l.contains(" map ")).count(),
        if mode == "rules" { 4 } else { 2 }
    );

    Ok(())
}

fn geometry(d: &mut Driver, w: u32, width: u16, height: u16) -> io::Result<()> {
    eprintln!("waiting for window {w:#x} geometry {width}x{height}");

    loop {
        if matches!(d.event()?,Event::Configure{window,geometry,..} if window==w && geometry.width==width && geometry.height==height)
        {
            return Ok(());
        }
    }
}

fn key(d: &mut Driver, w: u32, expected: u8, down: bool) -> io::Result<()> {
    loop {
        if matches!(d.event()?,Event::Key{window,code,pressed} if window==w && code==expected && pressed==down)
        {
            return Ok(());
        }
    }
}

fn wait_line(reader: &mut impl BufRead, expected: &str) -> io::Result<()> {
    eprintln!("waiting for client event {expected:?}");
    let mut text = String::new();

    loop {
        text.clear();

        if reader.read_line(&mut text)? == 0 {
            return Err(io::Error::other(format!("EOF waiting for {expected}")));
        }

        if text.trim() == expected {
            return Ok(());
        }
    }
}

fn focused(d: &mut Driver, w: u32) -> io::Result<()> {
    loop {
        if matches!(d.event()?,Event::Focus{window,entered:true} if window==w) {
            return Ok(());
        }
    }
}
