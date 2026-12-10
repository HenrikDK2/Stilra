//! The idle desktop fixture: a private bus with its services, the desktop clients and the greeter
//! (setup half of bench_energy_idle.py).

use super::Ctx;
use super::idle_support::{BUS_CONFIG, last, launch, process_id, quiet, sibling, wait_for};
use super::launch::Io;
use super::lines::Kid;
use super::logtail::{LogTail, compositor_log, contains};
use super::session::Session;
use crate::common::Result;
use std::fs;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

const PORTAL_OWNER: &str = "org.freedesktop.impl.portal.desktop.wm";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";

type Env = Vec<(String, String)>;
/// Processes of the fixture by the name their idle row carries.
pub type Peers = Vec<(String, u32)>;

/// The fixture's private bus, reached through wm-bench's stilra-dbus client.
pub struct Bus {
    address: String,
    bench: PathBuf,
}

impl Bus {
    /// Block until `name` has an owner (`wm-bench portal wait-owner`).
    pub fn wait_owner(&self, name: &str) -> Result<()> {
        let status = Command::new(&self.bench)
            .args(["portal", "wait-owner", &self.address, name])
            .stdout(Stdio::null())
            .status()
            .map_err(|e| format!("wm-bench portal wait-owner: {e}"))?;

        status
            .success()
            .then_some(())
            .ok_or_else(|| format!("{name} never appeared on the private bus"))
    }
}

/// Own the fixture names (login1, PolicyKit1, NetworkManager) with `wm-bench portal agents` and
/// let it answer the agents' registration calls; it holds the names while the run keeps it.
fn start_agents(
    ctx: &Ctx,
    session: &mut Session,
    keep: &mut Vec<Kid>,
    env: &Env,
    bus: &Bus,
) -> Result<Peers> {
    let agents_args = ["portal", "agents", bus.address.as_str()];
    let pipes = [Io::Pipe, Io::Pipe, Io::Log];
    launch(session, keep, &bus.bench, &agents_args, env, pipes)?;
    let agents = keep.len() - 1;
    let answered = |keep: &[Kid], line: &str| keep[agents].receive(Some(line), ctx.timeout);
    answered(keep, "owned")?;
    let binary = sibling(ctx, "stilra-polkit");
    let polkit = launch(
        session,
        keep,
        &binary,
        &["--watch-parent"],
        env,
        [Io::Pipe, Io::Log, Io::Log],
    )?;

    for member in ["GetSessionByPID", "Get", "RegisterAuthenticationAgent"] {
        answered(keep, &format!("answered {member}"))?;
    }

    let args = ["--watch-parent", "--network"];
    let network = launch(
        session,
        keep,
        &binary,
        &args,
        env,
        [Io::Pipe, Io::Log, Io::Log],
    )?;
    answered(keep, "answered RegisterWithCapabilities")?;

    Ok(vec![
        ("polkit".to_owned(), polkit),
        ("network-agent".to_owned(), network),
    ])
}

/// Private bus, PipeWire, WirePlumber, the portal and the agents.
pub fn services(
    ctx: &Ctx,
    session: &mut Session,
    keep: &mut Vec<Kid>,
) -> Result<(Env, Bus, Peers)> {
    let root = session.path.clone();
    let config = root.join("bus.conf");
    let escaped = root.display().to_string();
    fs::write(&config, BUS_CONFIG.replace("{root}", &escaped)).map_err(|e| e.to_string())?;
    let address = format!("unix:path={escaped}/bus");
    let env: Env = vec![
        ("DBUS_SESSION_BUS_ADDRESS".into(), address.clone()),
        ("DBUS_SYSTEM_BUS_ADDRESS".into(), address.clone()),
        ("PIPEWIRE_RUNTIME_DIR".into(), escaped),
        ("STILRA_SESSION".into(), "1".into()),
        ("XDG_CURRENT_DESKTOP".into(), "wm".into()),
        ("XDG_SESSION_TYPE".into(), "wayland".into()),
    ];
    fs::create_dir(root.join("services")).map_err(|e| e.to_string())?;
    let flag = format!("--config-file={}", config.display());
    let args = [flag.as_str(), "--nofork", "--print-address=1"];
    let daemon = launch(
        session,
        keep,
        Path::new("dbus-daemon"),
        &args,
        &env,
        [Io::Null, Io::Pipe, Io::Log],
    )?;
    let printed = last(keep)?.receive(None, ctx.timeout)?;

    if !printed.starts_with(&format!("{address},")) {
        return Err("private D-Bus daemon returned a foreign address".into());
    }

    let bus = Bus {
        address: address.clone(),
        bench: session.bench.clone(),
    };

    let pipewire = launch(
        session,
        keep,
        Path::new("pipewire"),
        &[] as &[&str],
        &env,
        quiet(),
    )?;
    wait_for(&root.join("pipewire-0"), ctx.timeout, "the PipeWire socket")?;
    let policy = ["--profile", "policy"];
    let wireplumber = launch(
        session,
        keep,
        Path::new("wireplumber"),
        &policy,
        &env,
        quiet(),
    )?;
    let portal = launch(
        session,
        keep,
        &sibling(ctx, "wm-portal"),
        &[] as &[&str],
        &env,
        quiet(),
    )?;
    bus.wait_owner(PORTAL_OWNER)?;
    let mut peers = start_agents(ctx, session, keep, &env, &bus)?;
    peers.extend([
        ("D-Bus".to_owned(), daemon),
        ("PipeWire".to_owned(), pipewire),
        ("WirePlumber".to_owned(), wireplumber),
        ("portal".to_owned(), portal),
    ]);

    Ok((env, bus, peers))
}

/// Start the desktop clients and wait until their surfaces are mapped.
pub fn desktop(
    ctx: &Ctx,
    session: &mut Session,
    keep: &mut Vec<Kid>,
    env: &Env,
    bus: &Bus,
) -> Result<Peers> {
    let state = session
        .env
        .iter()
        .find(|(name, _)| name == "XDG_STATE_HOME");
    let state = state
        .map(|(_, value)| value.clone())
        .ok_or("session has no XDG_STATE_HOME")?;
    let path = compositor_log(&state);
    let before = fs::read(&path).map_or(0, |bytes| bytes.iter().filter(|b| **b == b'\n').count());
    let mut log = LogTail::open(path);
    let wm_pid = session.wm.pid();
    let bench = session.bench.clone();
    let wm_arg = wm_pid.to_string();
    let x_args = ["xsurface", wm_arg.as_str(), "keys", "0"];
    launch(
        session,
        keep,
        &bench,
        &x_args,
        &[],
        [Io::Pipe, Io::Pipe, Io::Log],
    )?;
    let connected = last(keep)?.receive(None, ctx.timeout)?;

    if !connected.starts_with("connect ") {
        return Err(format!("unexpected Xwayland client line {connected:?}"));
    }

    last(keep)?.receive(Some("enter"), ctx.timeout)?;
    let none = &[] as &[&str];
    let panel = launch(session, keep, &sibling(ctx, "panel"), none, env, quiet())?;
    let notify = launch(
        session,
        keep,
        &sibling(ctx, "stilra-notify"),
        none,
        env,
        quiet(),
    )?;
    bus.wait_owner(NOTIFICATIONS)?;
    let mut wallpaper = session.start_wallpaper(ctx)?;
    session.wait_layer(&mut wallpaper)?;
    let folder = session.path.join("idle-files");
    fs::create_dir(&folder).map_err(|e| e.to_string())?;
    let files = launch(
        session,
        keep,
        &sibling(ctx, "files"),
        &[&folder],
        env,
        quiet(),
    )?;
    session.send("Print")?;
    let osd = launch(
        session,
        keep,
        &sibling(ctx, "osd"),
        &["power"],
        env,
        quiet(),
    )?;
    let mut pending = vec![
        "app_id=Some(\"files\")",
        "namespace=\"screenshot\"",
        "namespace=\"osd",
    ];
    let end = Instant::now() + ctx.timeout * 5;

    for index in 0.. {
        let row = log.next_line(end, "desktop surfaces to map")?;

        if index >= before && contains(&row, b"msg=first map") {
            pending.retain(|needle| !contains(&row, needle.as_bytes()));
        }

        if pending.is_empty() {
            break;
        }
    }

    Ok(vec![
        ("panel".to_owned(), panel),
        ("notifications".to_owned(), notify),
        ("Files".to_owned(), files),
        ("wallpaper".to_owned(), wallpaper.pid()),
        ("wm (desktop)".to_owned(), wm_pid),
        ("OSD".to_owned(), osd),
        ("Xwayland".to_owned(), process_id(wm_pid, "Xwayland")?),
        ("screenshot".to_owned(), process_id(wm_pid, "screenshot")?),
    ])
}

/// A second compositor with the greeter; returns the greeter's pid and the open greetd socket.
pub fn greeter(
    ctx: &Ctx,
    session: &mut Session,
    keep: &mut Vec<Kid>,
) -> Result<(u32, UnixListener)> {
    let endpoint = session.path.join("greetd");
    let listener =
        UnixListener::bind(&endpoint).map_err(|e| format!("{}: {e}", endpoint.display()))?;
    let renderer = ctx.var("WM_BENCH_RENDERER").unwrap_or("software");
    let greeter = sibling(ctx, "stilra-greeter").display().to_string();
    let args = [
        "--backend",
        "headless",
        "--socket",
        "bench-greeter",
        "--size",
        &ctx.size,
        "--renderer",
        renderer,
        "--greeter",
        &greeter,
    ];
    let extra = [("GREETD_SOCK".to_owned(), endpoint.display().to_string())];
    let server = launch(
        session,
        keep,
        &sibling(ctx, "wm"),
        &args,
        &extra,
        [Io::Null, Io::Pipe, Io::Log],
    )?;
    last(keep)?.receive(Some("drawn"), ctx.timeout)?;

    Ok((process_id(server, "stilra-greeter")?, listener))
}
