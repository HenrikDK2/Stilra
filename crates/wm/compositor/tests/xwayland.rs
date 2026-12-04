#[path = "../../x11/examples/support/mod.rs"]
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
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts"))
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
    fs::write(
        dir.join("config"),
        "app Probe {\n global-keys = b\n exclusive-keys = e\n}\n",
    )?;
    let mut wm = Session(
        Command::new(dir.join("bin/wm"))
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
        d.c.background_pixel(w, 0x993311)?;
        d.c.map_window(w)?;
        loop {
            if matches!(d.event()?,Event::Map {window,..} if window==w) {
                break;
            }
        }
        d.c.clear_window(w)?;
        loop {
            if matches!(d.event()?,Event::Configure {window,geometry,..} if window==w && geometry.width==316 && geometry.height==236)
            {
                break;
            }
        }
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
        loop {
            if matches!(d.event()?,Event::Configure {window,geometry,..} if window==w && geometry.width==320 && geometry.height==240)
            {
                break;
            }
        }
        if generation == 1 {
            interactions(dir, pid, &mut d, root, w, &atoms, mode)?;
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

fn interactions(
    dir: &Path,
    pid: u32,
    d: &mut Driver,
    root: u32,
    w: u32,
    a: &wm_x11::wm::Atoms,
    mode: &str,
) -> io::Result<()> {
    let bin = dir.join("bin");
    let command = |path: &str| {
        let mut c = Command::new(bin.join(path));
        c.env("XDG_RUNTIME_DIR", dir)
            .env("WAYLAND_DISPLAY", "private")
            .env_remove("WAYLAND_SOCKET");
        c
    };
    let send = |keys: &[&str]| -> io::Result<()> {
        assert!(
            command("wm-bench")
                .arg("key")
                .args(keys)
                .stdout(Stdio::null())
                .status()?
                .success()
        );
        Ok(())
    };
    let seq = d.c.query_extension(b"XFIXES")?;
    let ext = d.reply(seq, |r| Ok(r.extension().unwrap()))?;
    let seq = d.c.extension_version(ext, 5, 0)?;
    d.reply(seq, |_| Ok(()))?;
    d.c.xfixes_select_selection_input(ext, w, a.clipboard, 7)?;
    d.c.flush()?;
    send(&["Super+f"])?;
    geometry(d, w, 316, 236)?;
    let prop = a.read(&mut d.c, w, a.state)?;
    assert!(!d.reply(prop, |r| Ok(
        r.property()?.words().unwrap().any(|id| id == a.fullscreen)
    ))?);
    send(&["a"])?;
    key(d, w, 38, true)?;
    key(d, w, 38, false)?;
    let popup = if mode == "rules" {
        assert!(
            command("examples/flow-client")
                .args(["95", "pointer"])
                .stderr(Stdio::null())
                .status()?
                .success()
        );
        loop {
            if matches!(d.event()?,Event::Button{window,button:1,pressed:true} if window==w) {
                break;
            }
        }
        let popup = d.c.allocate_id().unwrap();
        d.c.create_window(popup, root)?;
        d.c.set_override_redirect(popup, true)?;
        d.c.configure_window(popup, 15, &[180, 8, 12, 10])?;
        d.c.background_pixel(popup, 0x22bb44)?;
        d.c.select_input(popup, 1 << 17)?;
        d.c.map_window(popup)?;
        loop {
            if matches!(d.event()?,Event::Map{window,..} if window==popup) {
                break;
            }
        }
        d.c.clear_window(popup)?;
        let dialog = d.c.allocate_id().unwrap();
        d.c.create_window(dialog, root)?;
        d.c.configure_window(dialog, 12, &[40, 30])?;
        d.c.change_property(dialog, a.transient, 33, 32, &w.to_le_bytes())?;
        d.c.background_pixel(dialog, 0x3344bb)?;
        d.c.select_input(dialog, 1 << 17)?;
        d.c.map_window(dialog)?;
        loop {
            if matches!(d.event()?,Event::Map{window,..} if window==dialog) {
                break;
            }
        }
        d.c.clear_window(dialog)?;
        loop {
            if matches!(d.event()?,Event::Configure{window,geometry:g,..} if window==dialog && (g.x,g.y,g.width,g.height)==(140,105,40,30))
            {
                break;
            }
        }
        d.c.destroy_window(dialog)?;
        d.c.flush()?;
        Some(popup)
    } else {
        None
    };
    let mut native = Session(
        command("examples/flow-client")
            .args(["95", "paste"])
            .stderr(Stdio::piped())
            .spawn()?,
    );
    let mut output = BufReader::new(native.0.stderr.take().unwrap());
    wait_line(&mut output, "entered")?;
    geometry(d, w, 156, 236)?;
    if mode != "rules" {
        d.c.grab_key(root, 56, 0)?;
        let seq = d.c.get_input_focus()?;
        d.reply(seq, |_| Ok(()))?;
    }
    if mode == "rules" {
        send(&["e"])?;
        key(d, w, 26, true)?;
        key(d, w, 26, false)?;
    }
    send(&["b"])?;
    if mode == "rules" {
        key(d, w, 56, true)?;
        key(d, w, 56, false)?;
        let mut line = String::new();
        loop {
            line.clear();
            assert!(output.read_line(&mut line)? > 0);
            assert!(
                !matches!(line.trim(), "key 18" | "release 18"),
                "exclusive key reached the focused Wayland client"
            );
            if line.trim() == "release 48" {
                break;
            }
        }
    } else {
        wait_line(&mut output, "release 48")?;
        send(&["Super+Right"])?;
        // The focused sentinel orders observations of the unfocused key.
        let mut received = Vec::new();
        loop {
            match d.event()? {
                Event::Key {
                    code: 56, pressed, ..
                } => received.push(pressed),
                Event::Focus {
                    window,
                    entered: true,
                } if window == w => break,
                _ => {}
            }
        }
        send(&["z"])?;
        loop {
            if let Event::Key { code, pressed, .. } = d.event()? {
                if code == 52 && !pressed {
                    break;
                }
                if code == 56 {
                    received.push(pressed)
                }
            }
        }
        assert_eq!(
            received,
            if mode == "all" {
                vec![true, false]
            } else {
                vec![]
            }
        );
        send(&["Super+d"])?;
        loop {
            match d.event() {
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e),
            }
        }
        return Ok(());
    }
    let snapshot = "import sys, os\nfrom session_io import dump_frame\nsys.stdout.buffer.write(dump_frame(os.pidfd_open(int(sys.argv[1])), sys.argv[2]))";
    let dump = Command::new("python3")
        .args(["-B", "-c", snapshot])
        .arg(pid.to_string())
        .arg(dir.join("frame"))
        .env("PYTHONPATH", dir.join("scripts"))
        .output()?;
    assert!(dump.status.success());
    let pixels = &dump.stdout[b"P6\n320 240\n255\n".len()..];
    let pixel = |x: usize, y: usize| &pixels[(320 * y + x) * 3..(320 * y + x) * 3 + 3];
    assert_eq!(pixel(5, 5), [95; 3]);
    assert_eq!(pixel(165, 5), [0x99, 0x33, 0x11]);
    assert_eq!(pixel(180, 8), [0x22, 0xbb, 0x44]);
    assert_eq!(pixel(192, 8), [0x99, 0x33, 0x11]);
    d.c.destroy_window(popup.unwrap())?;
    d.c.flush()?;
    assert_eq!(pixel(0, 0), [68, 164, 218]);
    assert_eq!(pixel(160, 0), [54, 62, 68]);
    send(&["Super+Right"])?;
    focused(d,w)?;
    send(&["a"])?;
    key(d, w, 38, true)?;
    key(d, w, 38, false)?;
    send(&["Super+Shift+2"])?;
    wait_line(&mut output, "entered")?;
    send(&["Super+2"])?;
    focused(d, w)?;
    send(&["a"])?;
    key(d, w, 38, true)?;
    key(d, w, 38, false)?;
    send(&["Super+Shift+1"])?;
    send(&["Super+1"])?;
    focused(d, w)?;
    // Slot one follows the sent X window. Focus the native client to copy.
    send(&["Super+Right"])?;
    wait_line(&mut output, "entered")?;
    send(&["c"])?;
    wait_line(&mut output, "selection")?;
    // The source has installed the selection when it receives its Wayland offer.
    loop {
        if matches!(d.event()?,Event::SelectionOwner{selection,owner,..} if selection==a.clipboard && owner!=0)
        {
            break;
        }
    }
    d.c.convert_selection(w, a.clipboard, a.utf8, a.transfer, 0)?;
    loop {
        if let Event::SelectionNotify {
            target, property, ..
        } = d.event()?
            && target == a.utf8
        {
            assert_eq!(property, a.transfer);
            break;
        }
    }
    let seq = a.read(&mut d.c, w, a.transfer)?;
    d.reply(seq, |r| {
        assert_eq!(r.property()?.data, b"selected text");
        Ok(())
    })?;
    d.c.set_selection_owner(w, a.clipboard, 0)?;
    loop {
        if let Event::SelectionRequest {
            requestor,
            selection,
            target,
            property,
            time,
            ..
        } = d.event()?
        {
            assert_eq!(target, a.utf8);
            d.c.change_property(requestor, property, target, 8, b"X selection")?;
            d.c.selection_notify(requestor, selection, target, property, time)?;
            d.c.flush()?;
            break;
        }
    }
    wait_line(&mut output, "selection")?;
    send(&["Escape"])?;
    wait_line(&mut output, "pasted X selection")?;
    assert!(native.0.wait()?.success());
    send(&["Super+d"])?;
    loop {
        if matches!(d.event()?,Event::ClientMessage{window,kind,data,..} if window==w && kind==a.protocols && data[0]==a.delete)
        {
            break;
        }
    }
    let seq = d.c.get_geometry(root)?;
    d.reply(seq, |_| Ok(()))?;
    Ok(())
}
fn geometry(d: &mut Driver, w: u32, width: u16, height: u16) -> io::Result<()> {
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
