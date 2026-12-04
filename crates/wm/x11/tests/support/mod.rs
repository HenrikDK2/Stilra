#[path = "../../examples/support/mod.rs"]
mod driver;
pub(crate) use driver::Driver;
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

use wm_x11::Event;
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

pub(crate) struct Server {
    pub(crate) socket: PathBuf,
    pub(crate) cookie: Option<[u8; 16]>,
}

impl Server {
    pub(crate) fn connect(&self) -> io::Result<Driver> {
        let s = UnixStream::connect(&self.socket)?;
        Driver::new(s, self.cookie.as_ref().map(|cookie| cookie.as_slice()))
    }
}

pub(crate) fn private(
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

pub(crate) fn wait_for(d: &mut Driver, mut matches: impl FnMut(Event) -> bool) -> io::Result<()> {
    loop {
        if matches(d.event()?) {
            return Ok(());
        }
    }
}

pub(crate) fn window(d: &mut Driver, root: u32) -> io::Result<u32> {
    let id = d.c.allocate_id().unwrap();
    d.c.create_window(id, root)?;
    Ok(id)
}

pub(crate) fn sync(d: &mut Driver) -> io::Result<()> {
    let seq = d.c.get_input_focus()?;
    d.reply(seq, |_| Ok(()))
}

pub(crate) fn set_words(
    d: &mut Driver,
    w: u32,
    atom: u32,
    kind: u32,
    values: &[u32],
) -> io::Result<()> {
    let data: Vec<_> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    d.c.change_property(w, atom, kind, 32, &data)?;
    Ok(())
}
