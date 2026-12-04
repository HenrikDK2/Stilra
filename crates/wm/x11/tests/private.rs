#![forbid(unsafe_code)]
#[path = "../examples/support/mod.rs"]
mod support;
use std::os::linux::net::SocketAddrExt;
use std::{
    env, fs,
    io::{self, BufRead, BufReader, Read},
    os::unix::{
        fs::DirBuilderExt,
        net::{SocketAddr, UnixListener, UnixStream},
    },
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::Instant,
};
use support::Driver;
use wm_x11::{Event, Packet, ROOT_EVENTS};
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct Server {
    socket: PathBuf,
    cookie: Option<[u8; 16]>,
}
impl Server {
    fn connect(&self) -> io::Result<Driver> {
        let s = UnixStream::connect(&self.socket)?;
        Driver::new(s, self.cookie.as_ref().map(|cookie| cookie.as_slice()))
    }
}
fn private(
    name: &str,
    authenticated: bool,
    flow: impl FnOnce(&Server) -> io::Result<()>,
) -> io::Result<()> {
    if env::var_os("WM_X11_PRIVATE_CHILD").is_none() {
        if !env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .any(|p| p.join("Xvfb").is_file())
        {
            eprintln!("skipped {name}: Xvfb missing");
            return Ok(());
        }
        let dir = env::temp_dir().join(format!("wm-x11-{name}-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let dir = Dir(dir);
        fs::create_dir(dir.0.join(".X11-unix"))?;
        let now = Instant::now();
        let result = Command::new("timeout")
            .args([
                "20",
                "unshare",
                "--user",
                "--map-root-user",
                "--mount",
                "--net",
                "--pid",
                "--fork",
                "--kill-child",
                "sh",
                "-ec",
                r#"exec 9<"$2"
                   mount --make-rprivate /
                   mount --bind "$1" /tmp
                   exec /proc/self/fd/9 --exact "$3" --nocapture"#,
                "flow",
            ])
            .arg(&dir.0)
            .arg(env::current_exe()?)
            .arg(name)
            .env("WM_X11_PRIVATE_CHILD", "/tmp")
            .env("TMPDIR", "/tmp")
            .output()?;
        assert!(
            result.status.success(),
            "{}\n{}\n{}",
            result.status,
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        eprintln!("{name} {:.3}s", now.elapsed().as_secs_f64());
        return Ok(());
    }
    let dir = PathBuf::from(env::var_os("WM_X11_PRIVATE_CHILD").unwrap());
    let mut cookie = [0; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut cookie)?;
    let mut authority = vec![255, 255];
    for field in [&[][..], &[], b"MIT-MAGIC-COOKIE-1".as_slice(), &cookie] {
        authority.extend((field.len() as u16).to_be_bytes());
        authority.extend(field)
    }
    let auth = dir.join("auth");
    fs::write(&auth, authority)?;
    // Reserve display zero in this private network namespace; Xvfb chooses the next free number.
    let _zero = UnixListener::bind_addr(&SocketAddr::from_abstract_name(b"/tmp/.X11-unix/X0")?)?;
    let mut command = Command::new("Xvfb");
    if authenticated {
        command.arg("-auth").arg(&auth);
    } else {
        command.arg("-ac");
    }
    let mut server = Process(
        command
            .args([
                "-nopn",
                "-displayfd",
                "1",
                "-nolisten",
                "tcp",
                "-screen",
                "0",
                "640x480x24",
            ])
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let mut line = String::new();
    BufReader::new(server.0.stdout.take().unwrap()).read_line(&mut line)?;
    let n: u16 = line.trim().parse().map_err(io::Error::other)?;
    assert_ne!(n, 0);
    let socket = dir.join(format!(".X11-unix/X{n}"));
    flow(&Server {
        socket,
        cookie: authenticated.then_some(cookie),
    })
}
#[test]
fn managed_window() -> io::Result<()> {
    private("managed_window", true, management)
}
fn management(server: &Server) -> io::Result<()> {
    let mut d = server.connect()?;
    let root = d.c.setup().unwrap().screens[0].root;
    d.c.select_input(root, ROOT_EVENTS)?;
    let a = d.atoms()?;
    let owner = d.c.allocate_id().unwrap();
    d.c.create_window(owner, root)?;
    let seq = a.acquire(&mut d.c, owner, 0)?;
    assert_eq!(d.reply(seq, |r| Ok(r.id()))?, owner);
    a.announce(&mut d.c, root, owner, 0)?;
    a.publish(
        &mut d.c,
        root,
        owner,
        "wm-x11 test",
        &[a.check, a.net_name, a.active],
    )?;
    let seq = a.read(&mut d.c, root, a.check)?;
    d.reply(seq, |r| {
        assert_eq!(r.property()?.words().unwrap().next(), Some(owner));
        Ok(())
    })?;
    let mut second = server.connect()?;
    let seq = second.c.select_input(root, ROOT_EVENTS)?;
    second.c.flush()?;
    loop {
        second.c.read()?;
        if let Some(p) = second.c.next_packet()? {
            assert!(matches!(p,Packet::Error{sequence,code:10,..} if sequence==seq));
            break;
        }
    }
    let mut client = second;
    let window = client.c.allocate_id().unwrap();
    client.c.create_window(window, root)?;
    client
        .c
        .change_property(window, a.class, 31, 8, b"probe\0Probe\0")?;
    client.c.change_property(window, a.name, 31, 8, b"probe")?;
    client
        .c
        .change_property(window, a.protocols, 4, 32, &a.delete.to_le_bytes())?;
    client.c.map_window(window)?;
    client.c.flush()?;
    loop {
        if matches!(d.event()?,Event::MapRequest{window:w,..} if w==window) {
            break;
        }
    }
    let seq = a.read(&mut d.c, window, a.class)?;
    d.reply(seq, |r| {
        assert_eq!(
            r.property()?.class(),
            Some((b"probe".as_slice(), b"Probe".as_slice()))
        );
        Ok(())
    })?;
    d.c.configure_window(window, 15, &[12, 23, 320, 240])?;
    d.c.map_window(window)?;
    loop {
        if matches!(d.event()?,Event::Map{window:w,..} if w==window) {
            break;
        }
    }
    let seq = d.c.get_geometry(window)?;
    d.reply(seq, |r| {
        let g = r.geometry();
        assert_eq!((g.x, g.y, g.width, g.height), (12, 23, 320, 240));
        Ok(())
    })?;
    d.c.set_input_focus(window, 0)?;
    let seq = d.c.get_input_focus()?;
    assert_eq!(d.reply(seq, |r| Ok(r.id()))?, window);
    a.delete_window(&mut d.c, window, 0)?;
    d.c.flush()?;
    let Event::ClientMessage {
        window: target,
        kind,
        format,
        data,
    } = client.event()?
    else {
        panic!("expected WM_DELETE_WINDOW")
    };
    assert_eq!(
        (target, kind, format, data[0]),
        (window, a.protocols, 32, a.delete)
    );
    client.c.destroy_window(window)?;
    client.c.flush()?;
    loop {
        if matches!(d.event()?,Event::Destroy{window:w,..} if w==window) {
            break;
        }
    }

    d.c.destroy_window(owner)?;
    let seq = d.c.get_selection_owner(a.wm_selection)?;
    assert_eq!(d.reply(seq, |r| Ok(r.id()))?, 0);
    drop(d);
    Ok(())
}

fn wait_for(d: &mut Driver, mut matches: impl FnMut(Event) -> bool) -> io::Result<()> {
    loop {
        if matches(d.event()?) {
            return Ok(());
        }
    }
}
fn window(d: &mut Driver, root: u32) -> io::Result<u32> {
    let id = d.c.allocate_id().unwrap();
    d.c.create_window(id, root)?;
    Ok(id)
}
fn sync(d: &mut Driver) -> io::Result<()> {
    let seq = d.c.get_input_focus()?;
    d.reply(seq, |_| Ok(()))
}
fn set_words(d: &mut Driver, w: u32, atom: u32, kind: u32, values: &[u32]) -> io::Result<()> {
    let data: Vec<_> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    d.c.change_property(w, atom, kind, 32, &data)?;
    Ok(())
}
#[test]
fn window_policy() -> io::Result<()> {
    private("window_policy", true, |server| {
        let mut wm = server.connect()?;
        let mut client = server.connect()?;
        let root = wm.c.setup().unwrap().screens[0].root;
        wm.c.select_input(root, ROOT_EVENTS)?;
        let a = wm.atoms()?;
        let w = window(&mut client, root)?;
        client.c.configure_window(w, 15, &[5, 7, 90, 80])?;
        client.c.flush()?;
        wait_for(&mut wm, |event| {
            if let Event::ConfigureRequest {
                window,
                mask,
                geometry: g,
                ..
            } = event
            {
                assert_eq!(
                    (window, mask, g.x, g.y, g.width, g.height),
                    (w, 15, 5, 7, 90, 80)
                );
                true
            } else {
                false
            }
        })?;
        wm.c.configure_window(w, 15, &[5, 7, 90, 80])?;
        let seq = wm.c.get_geometry(w)?;
        wm.reply(seq, |r| {
            let g = r.geometry();
            assert_eq!((g.x, g.y, g.width, g.height), (5, 7, 90, 80));
            Ok(())
        })?;
        let popup = window(&mut client, root)?;
        client.c.set_override_redirect(popup, true)?;
        client.c.map_window(popup)?;
        client.c.flush()?;
        wait_for(&mut wm, |e| match e {
            Event::MapRequest { window, .. } if window == popup => {
                panic!("override-redirect map was intercepted")
            }
            Event::Map {
                window,
                override_redirect,
                ..
            } if window == popup => {
                assert!(override_redirect);
                true
            }
            _ => false,
        })?;
        let seq = wm.c.get_window_attributes(popup)?;
        assert!(wm.reply(seq, |r| Ok(r.override_redirect()))?);
        for pass in 0..2 {
            client.c.map_window(w)?;
            client.c.flush()?;
            wait_for(
                &mut wm,
                |e| matches!(e,Event::MapRequest{window,..} if window==w),
            )?;
            wm.c.map_window(w)?;
            wait_for(&mut wm, |e| matches!(e,Event::Map{window,..} if window==w))?;
            if pass == 0 {
                client.c.unmap_window(w)?;
                client.c.flush()?;
                wait_for(
                    &mut wm,
                    |e| matches!(e,Event::Unmap{window,..} if window==w),
                )?;
            }
        }
        wm.c.select_input(w, 1 << 22)?;
        sync(&mut wm)?;
        client
            .c
            .change_property(w, a.net_name, a.utf8, 8, b"updated")?;
        client.c.flush()?;
        wait_for(
            &mut wm,
            |e| matches!(e,Event::Property{window,atom,deleted:false,..} if window==w && atom==a.net_name),
        )?;
        let seq = a.read(&mut wm.c, w, a.net_name)?;
        wm.reply(seq, |r| {
            assert!(matches!(
                a.metadata(a.net_name, &r.property()?),
                Some(wm_x11::wm::Metadata::Title {
                    bytes: b"updated",
                    ..
                })
            ));
            Ok(())
        })?;
        client.c.delete_property(w, a.net_name)?;
        client.c.flush()?;
        wait_for(
            &mut wm,
            |e| matches!(e,Event::Property{window,atom,deleted:true,..} if window==w && atom==a.net_name),
        )?;
        let seq = a.read(&mut wm.c, w, a.net_name)?;
        wm.reply(seq, |r| {
            assert_eq!(r.property()?.kind, 0);
            Ok(())
        })?;
        a.take_focus(&mut wm.c, w, 123)?;
        wm.c.flush()?;
        assert!(
            matches!(client.event()?,Event::ClientMessage{window,kind,format:32,data} if window==w && kind==a.protocols && data[..2]==[a.take_focus,123])
        );
        client.c.set_input_focus(w, 0)?;
        sync(&mut client)?;
        a.set_active(&mut wm.c, root, w)?;
        let seq = a.read(&mut wm.c, root, a.active)?;
        wm.reply(seq, |r| {
            assert_eq!(r.property()?.data, w.to_le_bytes());
            Ok(())
        })?;
        client
            .c
            .client_message(root, ROOT_EVENTS, w, a.state, [1, a.fullscreen, 0, 1, 0])?;
        client.c.flush()?;
        wait_for(&mut wm, |e| {
            a.fullscreen_request(e, false) == Some((w, true))
        })?;
        a.set_fullscreen(&mut wm.c, w, &[], true, &mut Vec::new())?;
        let seq = a.read(&mut wm.c, w, a.state)?;
        wm.reply(seq, |r| {
            assert_eq!(r.property()?.data, a.fullscreen.to_le_bytes());
            Ok(())
        })?;
        let serial = 0xfedcba9876543210_u64;
        set_words(
            &mut client,
            w,
            a.surface_serial,
            6,
            &[serial as u32, (serial >> 32) as u32],
        )?;
        client.c.client_message(
            root,
            ROOT_EVENTS,
            w,
            a.surface_serial,
            [serial as u32, (serial >> 32) as u32, 0, 0, 0],
        )?;
        client
            .c
            .client_message(root, ROOT_EVENTS, w, a.surface_id, [77, 0, 0, 0, 0])?;
        client.c.flush()?;
        wait_for(&mut wm, |e| {
            a.surface_serial_message(e) == Some((w, serial))
        })?;
        wait_for(&mut wm, |e| a.surface_id(e) == Some((w, 77)))?;
        let seq = a.read(&mut wm.c, w, a.surface_serial)?;
        wm.reply(seq, |r| {
            assert_eq!(a.surface_serial(&r.property()?), Some(serial));
            Ok(())
        })?;
        client.c.reparent_window(w, popup, -5, 9)?;
        client.c.flush()?;
        wait_for(
            &mut wm,
            |e| matches!(e,Event::Reparent{window,parent,x:-5,y:9,..} if window==w && parent==popup),
        )?;
        wm.c.kill_client(w)?;
        sync(&mut wm)?;
        assert_eq!(
            client.c.read().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        Ok(())
    })
}

#[test]
fn metadata() -> io::Result<()> {
    use wm_x11::wm::Metadata;
    private("metadata", false, |server| {
        let mut wm = server.connect()?;
        let mut client = server.connect()?;
        let root = wm.c.setup().unwrap().screens[0].root;
        let a = wm.atoms()?;
        let w = window(&mut client, root)?;
        let sizes = [
            100, 1, 2, 3, 4, 50, 45, 700, 600, 4, 8, 1, 2, 3, 4, 12, 16, 5,
        ];
        let properties: &[(u32, u32, &[u32])] = &[
            (a.hints, a.hints, &[127, 1, 3, 4, 5, 6, 7, 8, 9]),
            (a.normal_hints, a.size_hints, &sizes),
            (a.transient, 33, &[root]),
            (a.window_type, 4, &[a.fullscreen, a.check]),
            (a.pid, 6, &[31337]),
            (a.motif, a.motif, &[15, 2, 3, u32::MAX, 5]),
            (a.protocols, 4, &[a.take_focus, a.delete]),
        ];
        for &(atom, kind, values) in properties {
            set_words(&mut client, w, atom, kind, values)?;
        }
        sync(&mut client)?;
        for &(atom, _, _) in properties {
            let seq = a.read(&mut wm.c, w, atom)?;
            wm.reply(seq, |r| {
                match a.metadata(atom, &r.property()?).unwrap() {
                    Metadata::Hints {
                        flags: 127,
                        input: true,
                        initial_state: 3,
                        icon_pixmap: 4,
                        icon_window: 5,
                        icon_position: (6, 7),
                        icon_mask: 8,
                        window_group: Some(9),
                    } if atom == a.hints => {}
                    Metadata::NormalHints {
                        flags: 100,
                        minimum: (50, 45),
                        maximum: (700, 600),
                        increment: (4, 8),
                        min_aspect: (1, 2),
                        max_aspect: (3, 4),
                        base: Some((12, 16)),
                        gravity: Some(5),
                    } if atom == a.normal_hints => {}
                    Metadata::TransientFor(parent) if atom == a.transient => {
                        assert_eq!(parent, root)
                    }
                    Metadata::Pid(31337) if atom == a.pid => {}
                    Metadata::WindowTypes(types) if atom == a.window_type => {
                        assert!(types.iter().eq([a.fullscreen, a.check]))
                    }
                    Metadata::Protocols(values) if atom == a.protocols => {
                        assert!(values.iter().eq([a.take_focus, a.delete]))
                    }
                    Metadata::MotifHints {
                        flags: 15,
                        functions: 2,
                        decorations: 3,
                        input_mode: -1,
                        status: 5,
                    } if atom == a.motif => {}
                    other => panic!("unexpected metadata for {atom}: {other:?}"),
                };
                Ok(())
            })?;
        }
        let seq = wm.c.get_atom_name(a.normal_hints)?;
        wm.reply(seq, |r| {
            assert_eq!(r.atom_name()?, b"WM_NORMAL_HINTS");
            Ok(())
        })
    })
}

#[test]
fn clipboard() -> io::Result<()> {
    private("clipboard", false, |server| {
        let mut wm = server.connect()?;
        let mut client = server.connect()?;
        let root = wm.c.setup().unwrap().screens[0].root;
        let owner = window(&mut client, root)?;
        let requestor = window(&mut wm, root)?;
        let seq = wm.c.intern_atom(b"CLIPBOARD", false)?;
        let selection = wm.reply(seq, |r| Ok(r.id()))?;
        for (name, version) in [(b"Composite".as_slice(), (0, 4)), (b"XFIXES", (1, 0))] {
            let seq = wm.c.query_extension(name)?;
            let ext = wm.reply(seq, |r| Ok(r.extension().expect("required Xvfb extension")))?;
            let seq = wm.c.extension_version(ext, version.0, version.1)?;
            wm.reply(seq, |r| {
                assert!(r.id() >= version.0);
                Ok(())
            })?;
            if name == b"Composite" {
                wm.c.composite_redirect_subwindows(ext, root, true)?;
            } else {
                wm.c.xfixes_select_selection_input(ext, requestor, selection, 7)?;
            }
        }
        sync(&mut wm)?;
        client.c.set_selection_owner(owner, selection, 0)?;
        client.c.flush()?;
        wait_for(
            &mut wm,
            |e| matches!(e,Event::SelectionOwner{window,owner:o,selection:s,subtype:0,..} if window==requestor && o==owner && s==selection),
        )?;
        let seq = wm.c.get_selection_owner(selection)?;
        assert_eq!(wm.reply(seq, |r| Ok(r.id()))?, owner);
        let target = 31;
        let property = selection;
        wm.c.convert_selection(requestor, selection, target, property, 0)?;
        wm.c.flush()?;
        let Event::SelectionRequest {
            time,
            owner: o,
            requestor: r,
            selection: s,
            target: t,
            property: p,
        } = client.event()?
        else {
            panic!("expected SelectionRequest")
        };
        assert_eq!(
            (o, r, s, t, p),
            (owner, requestor, selection, target, property)
        );
        client.c.change_property(r, p, t, 8, b"clipboard text")?;
        client.c.selection_notify(r, s, t, p, time)?;
        client.c.flush()?;
        wait_for(
            &mut wm,
            |e| matches!(e,Event::SelectionNotify{requestor:r,selection:s,target:t,property:p,..} if (r,s,t,p)==(requestor,selection,target,property)),
        )?;
        let seq =
            wm.c.get_property(requestor, property, target, 0, 100, true)?;
        wm.reply(seq, |r| {
            let p = r.property()?;
            assert_eq!(
                (p.kind, p.format, p.data),
                (target, 8, b"clipboard text".as_slice())
            );
            Ok(())
        })?;
        wm.c.set_selection_owner(requestor, selection, 0)?;
        wm.c.flush()?;
        wait_for(
            &mut client,
            |e| matches!(e,Event::SelectionClear{owner:o,selection:s,..} if o==owner && s==selection),
        )?;
        Ok(())
    })
}

#[test]
fn backpressure() -> io::Result<()> {
    private("backpressure", true, |server| {
        let mut observer = server.connect()?;
        let stream = UnixStream::connect(&server.socket)?;
        let mode = stream.try_clone()?;
        let mut writer = Driver::new(
            stream,
            server.cookie.as_ref().map(|cookie| cookie.as_slice()),
        )?;
        mode.set_nonblocking(true)?;
        let root = observer.c.setup().unwrap().screens[0].root;
        let w = window(&mut observer, root)?;
        observer.c.select_input(w, 1 << 22)?;
        observer.c.grab_server()?;
        sync(&mut observer)?;
        // Distinct predefined atom IDs let the observer verify every payload.
        const PROPERTIES: u32 = 64;
        for atom in 1..=PROPERTIES {
            writer
                .c
                .change_property(w, atom, 31, 8, &[atom as u8; 49152])?;
        }
        writer.c.flush()?;
        assert!(
            writer.c.wants_write(),
            "3 MiB burst must exceed the grabbed server's socket buffer"
        );
        observer.c.ungrab_server()?;
        // A PropertyNotify acknowledges server consumption and drives the next
        // nonblocking flush. The outer timeout detects a blocking writer.
        for atom in 1..=PROPERTIES {
            assert!(
                matches!(observer.event()?,Event::Property{window,atom:a,deleted:false,..} if window==w && a==atom)
            );
            writer.c.flush()?;
        }
        assert!(!writer.c.wants_write());
        for atom in 1..=PROPERTIES {
            let seq = observer.c.get_property(w, atom, 31, 0, 16384, false)?;
            observer.reply(seq, |r| {
                let p = r.property()?;
                assert_eq!(p.remaining, 0);
                assert_eq!(p.data.len(), 49152);
                assert!(p.data.iter().all(|&b| b == atom as u8));
                Ok(())
            })?;
        }
        Ok(())
    })
}
