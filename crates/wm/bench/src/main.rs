mod buffers;
mod content;
mod pointer;
mod surface;
mod xsurface;
use std::{
    env, fs,
    io::{self, BufRead, Write},
    os::{
        fd::AsFd,
        unix::{
            fs::{MetadataExt, OpenOptionsExt},
            net::UnixStream,
            process::CommandExt,
        },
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

use wm_sys::time::monotonic_ns;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const KEYMAP: &[u8] = b"xkb_keymap { xkb_keycodes { include \"evdev+aliases(qwerty)\" }; xkb_types { include \"complete\" }; xkb_compat { include \"complete\" }; xkb_symbols { include \"pc+us+inet(evdev)\" }; };\0";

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

fn combo(text: &str) -> Result<(u32, u32)> {
    let mut parts = text.rsplit('+');
    let key = parts.next().unwrap();
    let mut mask = 0;
    for modifier in parts {
        mask |= match modifier.to_ascii_lowercase().as_str() {
            "super" => 64,
            "alt" => 8,
            "ctrl" => 4,
            "shift" => 1,
            _ => return Err(format!("unknown modifier {modifier}").into()),
        };
    }
    let lower = key.to_ascii_lowercase();
    for (row, start) in [
        ("1234567890-=", 2),
        ("qwertyuiop[]", 16),
        ("asdfghjkl;'\x60", 30),
        ("zxcvbnm,./", 44),
    ] {
        if lower.len() == 1
            && let Some(i) = row.find(&lower)
        {
            return Ok((start + i as u32, mask));
        }
    }
    let code = match lower.as_str() {
        "return" | "enter" => 28,
        "space" => 57,
        "up" => 103,
        "down" => 108,
        "left" => 105,
        "right" => 106,
        "f11" => 87,
        "f12" => 88,
        f if f.starts_with('f') => match f[1..].parse::<u32>()? {
            n @ 1..=10 => 58 + n,
            _ => return Err("unknown function key".into()),
        },
        "tab" => 15,
        "esc" | "escape" => 1,
        "backspace" => 14,
        "\\" => 43,
        _ => return Err(format!("unknown key {key}").into()),
    };
    Ok((code, mask))
}

fn private_connection() -> Result<Connection> {
    let runtime = PathBuf::from(env::var("XDG_RUNTIME_DIR")?);
    let path = runtime.join(env::var("WAYLAND_DISPLAY")?).canonicalize()?;
    let owner = fs::metadata(&path)?.uid();
    let host_runtime = PathBuf::from(format!("/run/user/{owner}"));
    if path.parent() == Some(&host_runtime)
        && path
            .file_name()
            .is_some_and(|n| n.as_encoded_bytes().starts_with(b"wayland-"))
    {
        return Err("select a private compositor socket".into());
    }
    Ok(Connection::from_socket(UnixStream::connect(path)?)?)
}

fn keyboard(args: &[String], stream: bool) -> Result<()> {
    let runtime = PathBuf::from(env::var("XDG_RUNTIME_DIR")?);
    let conn = private_connection()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let qh = queue.handle();
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(&qh, 1..=1, ())?;
    let manager = globals.bind::<ZwpVirtualKeyboardManagerV1, _, _>(&qh, 1..=1, ())?;
    let vk = manager.create_virtual_keyboard(&seat, &qh, ());
    let tmp = runtime.join(format!(".wm-keymap-{}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .read(true)
        .mode(0o600)
        .open(&tmp)?;
    fs::remove_file(tmp)?;
    file.write_all(KEYMAP)?;
    vk.keymap(1, file.as_fd(), KEYMAP.len() as u32);
    queue.roundtrip(&mut State)?;
    let send = |arg: &str| -> Result<()> {
        let (edge, combo_text) = arg.split_once(':').unwrap_or(("tap", arg));
        if !matches!(edge, "tap" | "down" | "up") {
            return Err("expected down: or up:".into());
        }
        let (key, mask) = combo(combo_text)?;
        vk.modifiers(mask, 0, 0, 0);
        let ns = monotonic_ns();
        let ms = (ns / 1_000_000) as u32;
        if edge != "up" {
            vk.key(ms, key, 1)
        }
        if edge != "down" {
            vk.key(ms, key, 0)
        }
        vk.modifiers(0, 0, 0, 0);
        conn.flush()?;
        println!("{ns}");
        io::stdout().flush()?;
        Ok(())
    };
    if stream {
        println!("ready");
        for line in io::stdin().lock().lines() {
            send(&line?)?;
        }
    } else {
        if args.is_empty() {
            return Err("key needs a combo".into());
        }
        for arg in args {
            send(arg)?;
        }
        queue.roundtrip(&mut State)?;
    }
    Ok(())
}

fn make_wallpaper(args: &[String]) -> Result<()> {
    use std::io::Write;
    let [size, seed, path] = args else {
        return Err("expected size, seed and output path".into());
    };
    let (w, h) = size.split_once('x').ok_or("invalid wallpaper size")?;
    let (w, h) = (w.parse::<usize>()?, h.parse::<usize>()?);
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) {
        return Err("invalid wallpaper size".into());
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(out, "P6\n{w} {h}\n255")?;
    content::draw(&mut out, "wallpaper", w, h, seed.parse()?, "ppm")?;
    out.flush()?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("wallpaper") => make_wallpaper(&args[1..]),
        Some("pointer") => pointer::run(&args[1..]),
        Some("key") => keyboard(&args[1..], false),
        Some("busy") => loop {
            std::hint::spin_loop();
        },
        Some("xsurface")=>xsurface::run(&args[1..]),
        Some("surface") => surface::run(),
        Some("stream") => keyboard(&[], true),
        Some("latency" | "resources" | "xwayland") => {
            let error = Command::new("python3")
                .arg("-c")
                .args([r#"import sys, types
for name in ("bench_session", "bench_xwayland", "bench_drag"):
    module = types.ModuleType(name)
    sys.modules[name] = module
    exec(compile(sys.argv.pop(1), name + ".py", "exec"), module.__dict__)
exec(compile(sys.argv.pop(1), "driver.py", "exec"))"#,
                    include_str!("bench_session.py"),include_str!("bench_xwayland.py"),include_str!("bench_drag.py"),include_str!("driver.py")])
                .args(args)
                .env("WM_BENCH_EXE", env::current_exe()?)
                .exec();
            Err(error.into())
        }
        _ => Err("usage: wm-bench key COMBO... | pointer [move X Y | button left|right down|up | drag left|right X Y] | latency --scenario focus|launch|drag --iterations N [--load] | resources".into()),
    }
}
