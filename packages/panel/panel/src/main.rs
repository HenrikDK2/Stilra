#![forbid(unsafe_code)]
mod app_menu;
mod app_tip;
mod blur;
mod calendar;
mod clock;
mod config;
mod content;
mod damage;
mod desktop;
mod details;
mod dock;
mod drawer;
mod icon_idle;
mod input;
mod live;
mod paint;
mod pin;
mod popup;
mod protocol;
mod providers;
mod rail_actions;
mod scale;
mod screen;
mod services;
mod sync;
mod text;
mod widgets;

use clock::ClockSource;
use content::Content;
use protocol::State;
use screen::Screen;
use std::{cell::RefCell, error::Error, time::Duration};
use stilra_app::{Runtime, wl::Source};
use stilra_sys::{
    event::{Signals, Timer},
    inotify::Watch,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn run() -> Result<()> {
    let explicit = config::explicit_path()?;
    let (path, config) = config::startup(explicit.as_deref());
    let timer = Timer::new()?;
    let content = RefCell::new(Content::new(config, &timer)?);

    let signals = Signals::new()?;
    let (mut source, globals) = Source::connect()?;
    let handle = source.handle();
    let mut state = State::new(&globals, &handle)?;
    source.roundtrip(&mut state)?;
    let mut runtime = Runtime::new(source)?;
    let events = runtime.attach(
        services::ServiceEvents(&content),
        |state: &mut State, ()| {
            state.update_status(&content.borrow().services);
            Ok(())
        },
    )?;
    runtime.on_readable(&signals.termination, |_, _| Ok(false))?;
    runtime.on_readable(timer, |state, timer| {
        timer.consume()?;
        let mut content = content.borrow_mut();
        content.clock = content.services.system.clock.arm_minute(timer)?;
        state.minute_tick(&mut content);
        Ok(true)
    })?;
    let tooltip = runtime.after(Duration::ZERO, |state| {
        state.show_tooltips();
        Ok(())
    })?;
    tooltip.cancel()?;

    if let Some(path) = path.as_deref() {
        runtime.on_readable(Watch::new(path)?, |state, watch| {
            if watch.changed()? {
                state.apply_config(&mut content.borrow_mut(), config::load(Some(path)));
            }

            Ok(true)
        })?;
    }

    runtime.watch_directories(&stilra_desktop::application_dirs(), |state| {
        let mut content = content.borrow_mut();
        content.dock.reload();
        state.desktop.changed = true;

        // Flows wait for this line: earlier repaints are not this reload's.
        if content.measure {
            eprintln!("applications reloaded");
        }

        Ok(())
    })?;

    runtime.run_with_idle(
        &mut state,
        |state| {
            state.update_panel_status(&mut content.borrow_mut().services);

            if state
                .screens
                .iter()
                .any(|(_, screen)| !screen.commands.is_empty())
            {
                events.command(|source| {
                    state.apply_commands(&mut source.0.borrow_mut().services);
                    Ok(())
                })?;
            }

            let mut content = content.borrow_mut();
            state.apply_rail_actions(&mut content.dock, path.as_deref());
            state.arm_tooltip(&tooltip)?;
            state.sync_desktop(&mut content);
            state.sync_screens(&mut content, &handle)?;
            state.report_icons_idle(&mut content);
            state.desktop.changed = false;
            state.live.changed = false;

            Ok((None, content.icons.has_pending()))
        },
        |state| {
            state.load_icon(&mut content.borrow_mut());
            Ok(())
        },
    )
}

fn main() {
    if let Err(error) = run() {
        eprintln!("panel: {error}");
        std::process::exit(1)
    }
}
