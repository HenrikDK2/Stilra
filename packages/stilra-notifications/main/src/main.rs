//! Notifications daemon (binary stilra-notify): session notifications and native toasts.
#![forbid(unsafe_code)]

mod bars;
mod body;
mod config;
mod frame;
#[cfg(test)]
mod frame_tests;
mod input;
mod motion;
mod overlaps;
mod pacing;
mod reply;
mod service;
#[cfg(test)]
mod slide_fixture;
mod sprites;
mod stack_paint;
mod toast;
mod toast_actions;
#[cfg(test)]
mod toast_tests;
mod view;

use config::Config;
use service::Service;
use std::{io, time::Instant};
use stilra_app::Runtime;
use stilra_config::WatchedConfig;
use stilra_sys::event::Signals;
use view::State;

type Result<T> = std::io::Result<T>;

/// Off, this is the system allocator plus one relaxed load; profiling turns sampling on.
#[global_allocator]
static ALLOCATOR: stilra_sys_profiling::heap_profile::SamplingAllocator =
    stilra_sys_profiling::heap_profile::SamplingAllocator;

fn main() {
    // PERF: cap glibc malloc arenas before worker threads allocate so hide() trims RSS.
    stilra_sys::memory::tune_heap(2);
    let _logs = stilra_log::init("stilra-notify");
    stilra_app::command("stilra-notify", run);
}

fn run() -> Result<()> {
    let path = Config::path()?;
    let config = Config::load(path.as_deref())?;

    let service = match Service::new(path.clone(), config) {
        Ok(service) => service,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() =>
        {
            return Ok(());
        }

        Err(error) => return Err(error),
    };

    let signals = Signals::new()?;
    let (mut runtime, globals) = Runtime::connect()?;
    let queue = runtime.queue();
    let mut state = State::new(&globals, &queue)?;
    runtime.on_fonts_ready(|state: &mut State| state.changed = true)?;
    runtime.roundtrip(&mut state)?;
    runtime.on_readable(&signals.termination, |_, _| Ok(false))?;
    let handle = runtime.attach(service, |state: &mut State, ()| {
        state.changed = true;
        Ok(())
    })?;
    let watch = path
        .as_deref()
        .and_then(|path| WatchedConfig::open_writeback(path).ok());
    runtime.watch_config(
        watch,
        |path| Config::load(Some(path)),
        |state, config| match config {
            Ok(config) => state.config = Some(config),
            Err(error) => stilra_log::warn!("config", "notification settings kept: {error}"),
        },
    )?;

    let mut expiry = None;
    runtime.run(&mut state, |state| {
        let interacting = state.interacting();
        let next = handle.command(|service| {
            if let Some(config) = state.config.take() {
                service.configure(config)?;
                state.refresh_motion();
                state.changed = true;
            }

            if state.privacy {
                service.stop_sound();
            }

            service.server.hold(state.privacy, interacting);

            while let Some(command) = state.commands.pop_front() {
                use toast::Command;

                match command {
                    Command::Dismiss(id) => service.server.dismiss(&mut service.bus, id)?,
                    Command::Invoke(id, key) => {
                        service.server.action(&mut service.bus, id, &key, None)?
                    }
                    Command::More => {}
                    Command::Reply(id, body) => {
                        service
                            .server
                            .action(&mut service.bus, id, "inline-reply", Some(&body))?
                    }
                }

                state.changed = true;
            }

            let now = stilra_sys::time::instant();
            state.changed |= service.expire(now)?;
            Ok(service
                .server
                .history()
                .deadline()
                .map(|deadline| monotonic(&mut expiry, deadline, now)))
        })?;
        let wake = handle.state(|service| state.update(service, &queue))?;
        // Layout can cancel a reply. Resume expiry and bars even without animation.
        if interacting != state.interacting() {
            return Ok(Some(stilra_wlclient::monotonic_ns()));
        }
        Ok(match (next, wake) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        })
    })?;

    Ok(())
}

/// `deadline` on the monotonic timer clock, converted once per deadline: re-deriving
/// it from a fresh `now` every pass would move the timer by nanoseconds and re-arm it.
fn monotonic(cache: &mut Option<(Instant, u64)>, deadline: Instant, now: Instant) -> u64 {
    match *cache {
        Some((cached, ns)) if cached == deadline => ns,
        _ => {
            let ns = stilra_wlclient::monotonic_ns()
                .saturating_add(deadline.saturating_duration_since(now).as_nanos() as u64);
            *cache = Some((deadline, ns));
            ns
        }
    }
}
