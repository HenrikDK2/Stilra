//! `wm-bench`: input injection, benchmark clients and the Python measurement drivers.
mod buffers;
mod content;
mod damage;
mod gpu;
mod keyboard;
mod pointer;
mod slot_buffers;
mod surface;
mod surface_mode;
mod syncobj;
mod udmabuf;
mod xsurface;
use std::{
    env, fs,
    io::{self, BufRead, Write},
    os::{
        fd::AsFd,
        unix::{fs::MetadataExt, net::UnixStream, process::CommandExt},
    },
    path::PathBuf,
    process::Command,
};

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat},
};

use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};

use stilra_sys::time::monotonic_ns;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Surface and wallpaper size used when `WM_BENCH_SIZE` is unset.
const DEFAULT_SIZE: &str = "320x240";

/// Largest accepted surface or wallpaper width and height.
const MAX_DIMENSION: i32 = 8192;

const USAGE: &str = "usage: wm-bench COMMAND\n\
    \n\
    commands:\n\
    \x20 wallpaper WxH SEED PATH\n\
    \x20 key [tap:|down:|up:]COMBO...\n\
    \x20 stream\n\
    \x20 pointer [move X Y | button left|right down|up | scroll DY | drag left|right X Y]\n\
    \x20 surface [still|animate|progress [FRAMES]|gated [FRAMES]|commits|step|\
    keys|ready-keys|key-frames]\n\
    \x20 xsurface PID keys|properties COUNT\n\
    \x20 busy\n\
    \x20 latency --scenario focus|launch|drag|drag-over-tile|resize-visible-edge\n\
    \x20   --iterations N [--load]\n\
    \x20 resources\n\
    \x20 xwayland [--iterations N] [--maps N] [--sessions N] [--properties N] [--windows N]\n\
    \n\
    latency, resources and xwayland also take [--size WxH] [--output PATH]";

/// Runs the embedded Python drivers: the helper modules named below become importable,
/// then `driver.py` runs as `__main__`.
/// `sys.argv` carries the module sources first, then the driver command line.
const PYTHON_BOOTSTRAP: &str = r#"import sys, types
for name in (
    "bench_proc",
    "bench_session",
    "bench_xwayland",
    "bench_drag",
    "driver_latency",
    "driver_resources",
):
    module = types.ModuleType(name)
    sys.modules[name] = module
    exec(compile(sys.argv.pop(1), name + ".py", "exec"), module.__dict__)
exec(compile(sys.argv.pop(1), "driver.py", "exec"))"#;

/// Wayland dispatch state for clients that only bind globals and send requests.
struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ignore wl_seat::WlSeat);
delegate_noop!(State: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(State: ignore ZwpVirtualKeyboardV1);

/// Connect to the compositor socket, refusing the host's own `wayland-*` socket.
fn private_connection() -> Result<Connection> {
    let runtime = PathBuf::from(env::var("XDG_RUNTIME_DIR")?);
    let path = runtime.join(env::var("WAYLAND_DISPLAY")?).canonicalize()?;
    let owner = fs::metadata(&path)?.uid();
    let host_runtime = PathBuf::from(format!("/run/user/{owner}"));
    let is_host_socket = path.parent() == Some(&host_runtime)
        && path
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().starts_with(b"wayland-"));
    if is_host_socket {
        return Err("select a private compositor socket".into());
    }

    Ok(Connection::from_socket(UnixStream::connect(path)?)?)
}

/// Write a deterministic `WxH` wallpaper as binary PPM.
fn make_wallpaper(args: &[String]) -> Result<()> {
    let [size, seed, path] = args else {
        return Err("expected size, seed and output path".into());
    };

    let (width, height) = size.split_once('x').ok_or("invalid wallpaper size")?;
    let (width, height) = (width.parse::<usize>()?, height.parse::<usize>()?);
    let valid_range = 1..=MAX_DIMENSION as usize;

    if !valid_range.contains(&width) || !valid_range.contains(&height) {
        return Err("invalid wallpaper size".into());
    }

    let mut out = io::BufWriter::new(fs::File::create(path)?);
    writeln!(out, "P6\n{width} {height}\n255")?;
    content::draw(&mut out, "wallpaper", width, height, seed.parse()?, "ppm")?;
    out.flush()?;

    Ok(())
}

/// Replace this process with the Python driver for `latency`, `resources` or `xwayland`.
fn exec_python_driver(args: &[String]) -> Result<()> {
    let error = Command::new("python3")
        .arg("-c")
        .arg(PYTHON_BOOTSTRAP)
        .args([
            include_str!("bench_proc.py"),
            include_str!("bench_session.py"),
            include_str!("bench_xwayland.py"),
            include_str!("bench_drag.py"),
            include_str!("driver_latency.py"),
            include_str!("driver_resources.py"),
            include_str!("driver.py"),
        ])
        .args(args)
        .env("WM_BENCH_EXE", env::current_exe()?)
        .exec();
    Err(error.into())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let command_args = args.get(1..).unwrap_or_default();

    match args.first().map(String::as_str) {
        Some("wallpaper") => make_wallpaper(command_args),
        Some("pointer") => pointer::run(command_args),
        Some("key") => keyboard::run(command_args, false),
        Some("busy") => loop {
            std::hint::spin_loop();
        },
        Some("xsurface") => xsurface::run(command_args),
        Some("surface") => surface::run(command_args),
        Some("stream") => keyboard::run(&[], true),
        Some("latency" | "resources" | "xwayland") => exec_python_driver(&args),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
}
