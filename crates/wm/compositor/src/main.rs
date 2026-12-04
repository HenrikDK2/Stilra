mod backend;
mod handlers;
mod input;
mod render;
mod spawn;
mod state;
mod trace;
use state::State;
use std::{
    io::{self, Write},
    os::fd::AsFd,
    path::PathBuf,
    sync::Arc,
};
use wayland_server::{Display, ListeningSocket};
use wm_sys::event::Poll;

fn read_config(
    explicit: Option<PathBuf>,
    modifier: u32,
) -> Result<wm_core::config::Config, String> {
    let required = explicit.is_some();
    let path = explicit.or_else(|| {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(|dir| PathBuf::from(dir).join("wm/config"))
    });
    if let Some(path) = path {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let text = std::str::from_utf8(&bytes).map_err(|err| {
                    let line = bytes[..err.valid_up_to()]
                        .iter()
                        .filter(|&&b| b == b'\n')
                        .count()
                        + 1;
                    format!("{}:{line}: invalid UTF-8", path.display())
                })?;
                return wm_core::config::Config::parse(text, modifier)
                    .map_err(|why| format!("{}:{why}", path.display()));
            }
            Err(err) if !required && err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("{}: {err}", path.display())),
        }
    }
    wm_core::config::Config::parse("", modifier)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut trace_events = 1 << 18;
    let mut refresh = 120u32;
    let mut name = None;
    let mut config = None;
    let mut size = (1920, 1080);
    let mut path = None;
    let mut dump = None;
    let mut backend = "headless".to_string();
    let mut terminal = std::env::var("WM_TERMINAL").ok();
    let mut launcher = std::env::var("WM_LAUNCHER").ok();
    let mut modifier = wm_core::keymap::SUPER;
    let mut args = std::env::args().skip(1);
    while let Some(k) = args.next() {
        let v = args.next().ok_or("missing option value")?;
        match k.as_str() {
            "--config" => config = Some(PathBuf::from(v)),
            "--trace-events" => trace_events = v.parse()?,
            "--refresh" => {
                refresh = v.parse()?;
                if !(1..=1000).contains(&refresh) {
                    return Err("refresh must be 1..1000 Hz".into());
                }
            }
            "--socket" => {
                if std::path::Path::new(&v).file_name() != Some(v.as_ref()) || v.is_empty() {
                    return Err("expected socket basename".into());
                }
                name = Some(v)
            }
            "--size" => {
                let (w, h) = v.split_once('x').ok_or("expected WxH")?;
                size = (w.parse()?, h.parse()?);
                if !(5..=8192).contains(&size.0) || !(5..=8192).contains(&size.1) {
                    return Err("invalid size".into());
                }
            }
            "--trace" => path = Some(PathBuf::from(v)),
            "--dump" => dump = Some(PathBuf::from(v)),
            "--terminal" => terminal = Some(v),
            "--launcher" => launcher = Some(v),
            "--mod" => {
                modifier = match v.as_str() {
                    "alt" => wm_core::keymap::ALT,
                    "super" => wm_core::keymap::SUPER,
                    _ => return Err("unknown modifier".into()),
                }
            }
            "--backend" => backend = v,
            _ => return Err(format!("unknown option {k}").into()),
        }
    }
    if backend != "headless" && backend != "nested" {
        return Err("backend unavailable".into());
    }
    let config = read_config(config, modifier)?;
    let socket = if let Some(n) = name {
        ListeningSocket::bind(n)?
    } else {
        ListeningSocket::bind_auto("wayland", 1..64)?
    };
    let name = socket.socket_name().unwrap().to_str().unwrap();
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or("missing runtime directory")?;
    let socket_path = PathBuf::from(runtime).join(name);
    let lock_path = socket_path.with_extension("lock");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::remove_file(&socket_path);
        let _ = std::fs::remove_file(&lock_path);
        previous(info);
    }));
    let mut d = Display::new()?;
    let mut handle = d.handle();
    handlers::register(&handle);
    if backend == "headless" {
        handlers::virtual_pointer::register(&handle);
    }
    let terminal = terminal
        .or(config.terminal)
        .unwrap_or_else(|| "foot".into());
    let launcher = launcher
        .or(config.launcher)
        .unwrap_or_else(|| "lookapp".into());
    let programs = spawn::Programs::new(terminal, launcher, name.to_owned())?;
    let mut s = State::new(
        size.0,
        size.1,
        programs,
        trace::Trace::new(path, trace_events)?,
        modifier,
        config.layouts,
    )?;
    s.keys = config.keys;
    let poll = Poll::new()?;
    poll.watch(socket.as_fd(), 1)?;
    poll.watch(d.as_fd(), 2)?;
    poll.watch(s.programs.signals.as_fd(), 3)?;
    let mut timer = wm_sys::event::Timer::new()?;
    let mut armed = false;
    poll.watch(timer.as_fd(), 5)?;
    let mut nested = if backend == "nested" {
        let mut n = backend::nested::Nested::connect(&mut s)?;
        poll.watch(n.conn.as_fd(), 4)?;
        n.draw(&mut s)?;
        Some(n)
    } else {
        s.compose();
        None
    };
    println!("{name}");
    io::stdout().flush()?;
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        while !s.exit {
            match poll.wait()? {
                5 => {
                    timer.consume()?;
                    armed = false;
                    s.callbacks()
                }
                1 => {
                    while let Some(client) = socket.accept()? {
                        handle.insert_client(client, Arc::new(()))?;
                    }
                }
                2 => {
                    d.dispatch_clients(&mut s)?;
                    s.cleanup();
                }
                4 => nested.as_mut().unwrap().dispatch(&mut s)?,
                3 => match s.programs.signals.read()? {
                    1 | 2 | 3 | 15 => s.exit = true,
                    17 => s.programs.reap(),
                    10 => {
                        if let Some(p) = &dump {
                            backend::headless::dump(p, s.w, s.h, &s.frame)?
                        }
                    }
                    _ => {}
                },
                _ => unreachable!(),
            }
            s.flush_configures();
            if let Some(n) = &mut nested {
                n.draw(&mut s)?;
                n.conn.flush()?;
            } else {
                if s.compose() {
                    s.seq += 1;
                    s.trace.push(trace::Event::Number("frame", s.seq))
                }
                let pending = s.pending_callbacks();
                if pending != armed {
                    timer.set(if pending {
                        1_000_000_000 / u64::from(refresh)
                    } else {
                        0
                    })?;
                    armed = pending;
                }
            }
            d.flush_clients()?;
        }
        Ok(())
    })();
    s.trace.write()?;
    result
}
