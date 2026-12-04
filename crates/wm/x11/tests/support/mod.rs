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
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Instant,
};

use wm_x11::Event;

/// Kills and reaps the child process on drop.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Removes the directory tree on drop.
struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A running private X server: its socket and the cookie, if authenticated.
pub(crate) struct Server {
    pub(crate) socket: PathBuf,
    pub(crate) cookie: Option<[u8; COOKIE_LEN]>,
}

impl Server {
    pub(crate) fn connect(&self) -> io::Result<Driver> {
        let stream = UnixStream::connect(&self.socket)?;
        Driver::new(stream, self.cookie.as_ref().map(|cookie| cookie.as_slice()))
    }
}

/// Environment variable marking the process running inside the private namespace.
const CHILD_MARKER: &str = "WM_X11_PRIVATE_CHILD";

/// Seconds before a hung namespace child is killed.
const CHILD_TIMEOUT_SECONDS: &str = "20";

/// Size in bytes of the MIT-MAGIC-COOKIE-1 secret.
const COOKIE_LEN: usize = 16;

/// Xauthority family value meaning "wildcard".
const XAUTH_FAMILY_WILDCARD: [u8; 2] = [255, 255];

/// Shell script run in the namespace: bind the private directory over /tmp,
/// then re-exec this test binary for one flow.
const NAMESPACE_SCRIPT: &str = r#"exec 9<"$2"
                   mount --make-rprivate /
                   mount --bind "$1" /tmp
                   exec /proc/self/fd/9 --exact "$3" --nocapture"#;

/// Core protocol error code BadAccess.
pub(crate) const ERROR_BAD_ACCESS: u8 = 10;

/// Event mask bit for property changes.
pub(crate) const EVENT_MASK_PROPERTY_CHANGE: u32 = 1 << 22;

/// Atoms predefined by the X11 protocol, used as property types.
pub(crate) const ATOM_ATOM: u32 = 4;
pub(crate) const ATOM_CARDINAL: u32 = 6;
pub(crate) const ATOM_STRING: u32 = 31;
pub(crate) const ATOM_WINDOW: u32 = 33;

/// ConfigureWindow mask covering x, y, width and height.
pub(crate) const CONFIGURE_GEOMETRY_MASK: u16 = 0b1111;

/// Runs `flow` against a private Xvfb. The first call (outside the namespace)
/// re-runs this test inside an unshared namespace; the child starts Xvfb.
pub(crate) fn private(
    name: &str,
    authenticated: bool,
    flow: impl FnOnce(&Server) -> io::Result<()>,
) -> io::Result<()> {
    match env::var_os(CHILD_MARKER) {
        None => run_in_namespace(name),
        Some(directory) => run_with_xvfb(PathBuf::from(directory), authenticated, flow),
    }
}

fn xvfb_installed() -> bool {
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .any(|directory| directory.join("Xvfb").is_file())
}

/// Re-runs the named test in a user, mount, net and pid namespace.
fn run_in_namespace(name: &str) -> io::Result<()> {
    if !xvfb_installed() {
        eprintln!("skipped {name}: Xvfb missing");
        return Ok(());
    }

    let dir = env::temp_dir().join(format!("wm-x11-{name}-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let dir = Dir(dir);
    fs::create_dir(dir.0.join(".X11-unix"))?;

    let started = Instant::now();
    let result = Command::new("timeout")
        .args([
            CHILD_TIMEOUT_SECONDS,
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
            NAMESPACE_SCRIPT,
            "flow",
        ])
        .arg(&dir.0)
        .arg(env::current_exe()?)
        .arg(name)
        .env(CHILD_MARKER, "/tmp")
        .env("TMPDIR", "/tmp")
        .output()?;

    assert!(
        result.status.success(),
        "{}\n{}\n{}",
        result.status,
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    eprintln!("{name} {:.3}s", started.elapsed().as_secs_f64());

    Ok(())
}

/// Writes an Xauthority file holding `cookie` for any display.
fn write_authority(path: &Path, cookie: &[u8; COOKIE_LEN]) -> io::Result<()> {
    let mut authority = XAUTH_FAMILY_WILDCARD.to_vec();
    let no_address: &[u8] = &[];
    let no_display_number: &[u8] = &[];

    for field in [
        no_address,
        no_display_number,
        b"MIT-MAGIC-COOKIE-1".as_slice(),
        cookie,
    ] {
        authority.extend((field.len() as u16).to_be_bytes());
        authority.extend(field)
    }

    fs::write(path, authority)
}

/// Starts Xvfb and returns it with the display number it chose.
fn start_xvfb(authority_path: &Path, authenticated: bool) -> io::Result<(Process, u16)> {
    let mut command = Command::new("Xvfb");

    if authenticated {
        command.arg("-auth").arg(authority_path);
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
    let display_number: u16 = line.trim().parse().map_err(io::Error::other)?;
    assert_ne!(display_number, 0);

    Ok((server, display_number))
}

/// Child side: start Xvfb in the namespace and run the flow against it.
fn run_with_xvfb(
    dir: PathBuf,
    authenticated: bool,
    flow: impl FnOnce(&Server) -> io::Result<()>,
) -> io::Result<()> {
    let mut cookie = [0; COOKIE_LEN];
    fs::File::open("/dev/urandom")?.read_exact(&mut cookie)?;

    let authority_path = dir.join("auth");
    write_authority(&authority_path, &cookie)?;

    // Reserve display zero in this private network namespace; Xvfb chooses the next free number.
    let _zero = UnixListener::bind_addr(&SocketAddr::from_abstract_name(b"/tmp/.X11-unix/X0")?)?;
    let (_xvfb, display_number) = start_xvfb(&authority_path, authenticated)?;

    flow(&Server {
        socket: dir.join(format!(".X11-unix/X{display_number}")),
        cookie: authenticated.then_some(cookie),
    })
}

/// Reads events until `matches` accepts one.
pub(crate) fn wait_for(
    driver: &mut Driver,
    mut matches: impl FnMut(Event) -> bool,
) -> io::Result<()> {
    loop {
        if matches(driver.event()?) {
            return Ok(());
        }
    }
}

/// Creates a window under `root` and returns its id.
pub(crate) fn window(driver: &mut Driver, root: u32) -> io::Result<u32> {
    let id = driver.c.allocate_id().unwrap();
    driver.c.create_window(id, root)?;

    Ok(id)
}

/// Id of the first screen's root window.
pub(crate) fn root_window(driver: &Driver) -> u32 {
    driver.c.setup().unwrap().screens[0].root
}

/// Round-trips a request so earlier requests are processed by the server.
pub(crate) fn sync(driver: &mut Driver) -> io::Result<()> {
    let sequence = driver.c.get_input_focus()?;

    driver.reply(sequence, |_| Ok(()))
}

pub(crate) fn set_words(
    driver: &mut Driver,
    window: u32,
    atom: u32,
    kind: u32,
    values: &[u32],
) -> io::Result<()> {
    let data: Vec<u8> = values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    driver.c.change_property(window, atom, kind, 32, &data)?;

    Ok(())
}
