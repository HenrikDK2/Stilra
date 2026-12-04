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
        let status = Command::new("timeout")
            .args(["20", "unshare", "--user", "--map-root-user", "--mount", "--net",
                "--pid", "--fork", "--kill-child", "sh", "-ec",
                r#"mount --make-rprivate /; mount --bind "$1" /tmp; exec "$2" --exact "$3" --nocapture"#,
                "flow"])
            .arg(&dir.0)
            .arg(env::current_exe()?)
            .arg(name)
            .env("WM_X11_PRIVATE_CHILD", "/tmp")
            .status()?;
        assert!(status.success(), "{status}");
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
