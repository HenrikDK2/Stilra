mod autostart;
mod backend;
mod config;
mod handlers;
mod input;
mod overlay;
mod render;
mod spawn;
mod state;
mod trace;
mod xwayland;
use state::State;
use std::{
    io::{self, Write},
    os::fd::AsFd,
    path::PathBuf,
    sync::Arc,
};
use wayland_server::{Display, ListeningSocket};
use wm_sys::event::Poll;

use config::read_config;
use wm_core::config::{Config, DEFAULT_CONFIG};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut trace_events = 1 << 18;
    let mut xkeys = xwayland::Keys::default();
    let mut xmode = xwayland::Mode::default();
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
            "--xwayland-keys" => xkeys = v.parse()?,
            "--xwayland" => xmode = v.parse()?,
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
    let mut watch = config::watch(config_path.as_deref(), !check && !kms_options.dry)?;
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
    let socket_path = PathBuf::from(&runtime).join(name);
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
    let commands = |c: &Config| config::commands(c, &terminal, &launcher);
    let (term, launch) = commands(&config);
    let plan = if backend == "kms" {
        Some(backend::kms::Plan::discover(&kms_options)?)
    } else {
        None
    };
    if let Some(p) = &plan {
        size = (p.mode.hdisplay.into(), p.mode.vdisplay.into())
    }
    handlers::output::register(
        &handle,
        match &plan {
            Some(plan) => plan.refresh_mhz(),
            None if backend == "headless" => (refresh * 1000) as i32,
            None => 60_000,
        },
    );
    let signals = wm_sys::event::Signals::new()?;
    let mut xserver = if xmode == xwayland::Mode::Off {
        None
    } else {
        Some(xwayland::Server::reserve(
            std::path::Path::new("/tmp"),
            std::path::Path::new(&runtime),
        )?)
    };
    let programs = spawn::Programs::new(
        signals,
        term.clone(),
        launch.clone(),
        name.to_owned(),
        xserver
            .as_ref()
            .map(|x| (x.display.as_str(), x.authority())),
    );
    let mut s = State::new(
        size.0,
        size.1,
        programs,
        trace::Trace::new(path, trace_events)?,
        modifier,
        config.layouts,
    )?;
    s.keys = config.keys;
    s.apps = config.apps;
    s.show_errors(&errors)?;
    s.xkeys = xkeys;
    let poll = Poll::new()?;
    s.notice.configure(term, launch, config_path.as_deref());
    s.notice.watch(&poll, watch.as_ref())?;
    poll.watch(socket.as_fd(), 1)?;
    poll.watch(d.as_fd(), 2)?;
    poll.watch(s.programs.signals.as_fd(), 3)?;
    poll.watch(s.programs.signals.termination.as_fd(), 9)?;
    if let Some(x) = &mut xserver {
        x.listen(&poll)?;
        if xmode == xwayland::Mode::On {
            x.start(&poll, &s.programs.signals, &mut handle)?;
        }
    }
    let mut timer = wm_sys::event::Timer::new()?;
    let mut armed = false;
    poll.watch(timer.as_fd(), 5)?;
    let tty = plan
        .as_ref()
        .map(|p| wm_sys::device::vt::Console::enter(&p.card))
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
    let mut starts = autostart::Autostart::new(&poll)?;
    println!("{name}");
    io::stdout().flush()?;
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        starts.configure(&s)?;
        while !s.exit {
            let token = poll.wait()?;
            match token {
                10 => s.expire_notice()?,
                autostart::TOKEN => starts.fired(&mut s, name)?,
                9 => break,
                8 => {
                    config::saved(
                        watch.as_mut().unwrap(),
                        config_path.as_deref(),
                        &mut s,
                        &commands,
                        &mut starts,
                        name,
                    )?;
                    if let Some(server) = &mut xserver {
                        server.rematch_classes();
                    }
                }

                xwayland::WIRE | xwayland::TRANSFER.. => {}
                xwayland::LISTENER => {
                    let x = xserver.as_mut().unwrap();
                    if let Err(e) = x.start(&poll, &s.programs.signals, &mut handle) {
                        eprintln!("Xwayland startup failed: {e}");
                        x.reject_pending()?;
                    }
                }
                xwayland::READY => xserver.as_mut().unwrap().ready()?,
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
                    (12, _) if kms.is_none() => s.exit=true,
                    (17,_)=>{s.programs.reap();if let Some(x)=&mut xserver{x.reap(&mut s,&poll)?;}},
                    (n @ (10 | 12), 128) if kms.is_some() => {
                        kms.as_mut().unwrap().switch(n == 10, &mut s)?
                    }
                    (10, _) if kms.is_none() => {
                        if let Some(p) = &dump {
                            backend::headless::dump(p, s.w, s.h, &s.frame)?
                        }
                    }
                    _ => {}
                },
                token if kms.is_some() => kms.as_mut().unwrap().dispatch(token, &mut s)?,
                _ => unreachable!(),
            }
            if let Some(x) = &mut xserver {
                x.update(&mut s, &poll, token)?;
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
