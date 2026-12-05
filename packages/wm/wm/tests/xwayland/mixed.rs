use super::*;

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "quality backlog: group related parameters"
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "quality backlog: simplify branches"
)]
pub(super) fn interactions(
    dir: &Path,
    pid: u32,
    d: &mut Driver,
    root: u32,
    w: u32,
    a: &stilra_x11::wm::Atoms,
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

    if mode == "rules" {
        d.c.change_property(w, a.net_name, a.utf8, 8, b"X11 panel flow")?;
        d.c.flush()?;
        assert!(
            command("examples/flow-client")
                .arg("foreign-x11")
                .status()?
                .success()
        );
    }

    let popup = if mode == "rules" {
        assert!(
            command("examples/flow-client")
                .args(["95", "pointer"])
                .stderr(Stdio::null())
                .status()?
                .success()
        );

        loop {
            if matches!(d.event()?,Event::Button{window,button:1,pressed:true,..} if window==w) {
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

    let pixels = requests::frame(dir, pid)?;
    let pixel = |x, y| requests::pixel(&pixels, x, y);
    assert_eq!(pixel(5, 5), [95; 3]);
    assert_eq!(pixel(165, 5), [0x99, 0x33, 0x11]);
    assert_eq!(pixel(180, 8), [0x22, 0xbb, 0x44]);
    assert_eq!(pixel(192, 8), [0x99, 0x33, 0x11]);
    fs::write(
        dir.join("new-config"),
        "layout mixed {\n columns = 60% 40%\n}\napp Probe {\n exclusive-keys = g\n}\n",
    )?;
    fs::rename(dir.join("new-config"), dir.join("config"))?;
    geometry(d, w, 124, 236)?;
    send(&["g"])?;
    key(d, w, 42, true)?;
    key(d, w, 42, false)?;
    d.c.destroy_window(popup.unwrap())?;
    d.c.flush()?;
    assert_eq!(pixel(0, 0), [68, 164, 218]);
    assert_eq!(pixel(160, 0), [54, 62, 68]);
    send(&["Super+Right", "a"])?;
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
