mod backend;
mod handlers;
mod input;
mod overlay;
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

use std::path::Path;
use wm_core::config::{Config, DEFAULT_CONFIG};

fn read_config(path: Option<&Path>, modifier: u32, required: bool) -> Result<Config, Vec<String>> {
    let source = if let Some(path) = path {
        match std::fs::read_to_string(path) {
            Ok(source) => source,
            Err(e) if !required && e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(vec![format!("{}: {e}", path.display())]),
        }
    } else {
        String::new()
    };
    Config::parse(&source, modifier).map_err(|errors| {
        let file = path.unwrap_or(Path::new("config")).to_string_lossy();
        errors.iter().map(|d| d.format(&file)).collect()
    })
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
    let mut kms_options = backend::kms::Options::default();
    let mut args = std::env::args().skip(1).peekable();
    let mut check = false;
    while let Some(k) = args.next() {
        if k == "--default-config" {
            print!("{DEFAULT_CONFIG}");
            return Ok(());
        }
        if k == "--check-config" {
            check = true;
            if args.peek().is_some_and(|p| !p.starts_with("--")) {
                config = args.next().map(PathBuf::from);
            }
            continue;
        }
        if k == "--dry-run" {
            kms_options.dry = true;
            continue;
        }
        let v = args.next().ok_or("missing option value")?;
        match k.as_str() {
            "--config" => config = Some(PathBuf::from(v)),
            "--card" => kms_options.card = Some(v.into()),
            "--output" => kms_options.output = Some(v),
            "--mode" => kms_options.mode = Some(v),
            "--vrr" => kms_options.vrr = Some(v),
            "--hdr" => {
                kms_options.hdr = match v.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err("expected --hdr off|on".into()),
                }
            }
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
    if !matches!(backend.as_str(), "headless" | "nested" | "kms") {
        return Err("backend unavailable".into());
    }
    let required = check && config.is_some();
    let config_path = config.or_else(|| {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(|d| PathBuf::from(d).join("wm/config"))
    });
    let mut watch = if check || kms_options.dry {
        None
    } else {
        config_path
            .as_deref()
            .map(wm_sys::inotify::Watch::new)
            .transpose()?
    };
    let loaded = read_config(config_path.as_deref(), modifier, required);
    if let Err(errors) = &loaded {
        eprintln!("{}", errors.join("\n"));
        if check {
            std::process::exit(1)
        }
    }
    if check {
        return Ok(());
    }
    let (config, errors) = match loaded {
        Ok(c) => (c, Vec::new()),
        Err(e) => (
            Config::parse("", modifier).expect("built-in configuration"),
            e,
        ),
    };
    if kms_options.dry {
        if backend != "kms" {
            return Err("--dry-run requires --backend kms".into());
        }
        backend::kms::Plan::discover(&kms_options)?;
        return Ok(());
    }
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
    let commands = |c: &Config| {
        (
            terminal
                .as_ref()
                .or(c.terminal.as_ref())
                .cloned()
                .unwrap_or_else(|| "foot".into()),
            launcher
                .as_ref()
                .or(c.launcher.as_ref())
                .cloned()
                .unwrap_or_else(|| "lookapp".into()),
        )
    };
    let (term, launch) = commands(&config);
    let programs = spawn::Programs::new(term, launch, name.to_owned())?;
    let plan = if backend == "kms" {
        wm_sys::device::vt::Console::check()?;
        Some(backend::kms::Plan::discover(&kms_options)?)
    } else {
        None
    };
    if let Some(p) = &plan {
        size = (p.mode.hdisplay.into(), p.mode.vdisplay.into())
    }
    let mut s = State::new(
        size.0,
        size.1,
        programs,
        trace::Trace::new(path, trace_events)?,
        modifier,
        config.layouts,
    )?;
    s.keys = config.keys;
    s.show_errors(&errors);
    let poll = Poll::new()?;
    if let Some(w) = &watch {
        poll.watch(w.as_fd(), 8)?
    }
    poll.watch(socket.as_fd(), 1)?;
    poll.watch(d.as_fd(), 2)?;
    poll.watch(s.programs.signals.as_fd(), 3)?;
    let mut timer = wm_sys::event::Timer::new()?;
    let mut armed = false;
    poll.watch(timer.as_fd(), 5)?;
    let tty = plan
        .as_ref()
        .map(|_| wm_sys::device::vt::Console::enter())
        .transpose()?;
    let mut kms = plan
        .as_ref()
        .zip(tty.as_ref())
        .map(|(p, t)| backend::kms::Session::new(p, t, &poll))
        .transpose()?;
    let mut nested = if backend == "nested" {
        let mut n = backend::nested::Nested::connect(&mut s)?;
        poll.watch(n.conn.as_fd(), 4)?;
        n.draw(&mut s)?;
        Some(n)
    } else {
        if let Some(k) = &mut kms {
            k.draw(&mut s)?
        } else {
            s.compose();
        }
        None
    };
    println!("{name}");
    io::stdout().flush()?;
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        while !s.exit {
            match poll.wait()? {
                8 => {
                    if watch.as_mut().unwrap().changed()? {
                        let status = match read_config(config_path.as_deref(), modifier, true) {
                            Ok(c) => {
                                let (term, launch) = commands(&c);
                                s.programs.configure(&term, &launch, name);
                                s.reload(c);
                                s.show_errors(&[]);
                                "ok"
                            }
                            Err(errors) => {
                                eprintln!("{}", errors.join("\n"));
                                s.show_errors(&errors);
                                "error"
                            }
                        };
                        s.trace.push(trace::Event::Config(status));
                        eprintln!("config {status}");
                    }
                }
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
                    10 if kms.is_some() => kms.as_mut().unwrap().switch(&poll, &mut s)?,
                    10 => {
                        if let Some(p) = &dump {
                            backend::headless::dump(p, s.w, s.h, &s.frame)?
                        }
                    }
                    _ => {}
                },
                token if kms.is_some() => kms.as_mut().unwrap().dispatch(token, &mut s)?,
                _ => unreachable!(),
            }
            s.flush_configures();
            if let Some(k) = &mut kms {
                k.draw(&mut s)?
            } else if let Some(n) = &mut nested {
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
    drop(kms);
    drop(plan);
    drop(tty);
    s.trace.write()?;
    result
}
