#![forbid(unsafe_code)]
#[path = "rail/app_menu.rs"]
mod app_menu;
#[path = "rail/app_tip.rs"]
mod app_tip;
#[path = "render/blur.rs"]
mod blur;
#[path = "dashboard/calendar.rs"]
mod calendar;
#[path = "status/clock.rs"]
mod clock;
mod config;
mod content;
#[path = "render/damage.rs"]
mod damage;
#[path = "session/desktop.rs"]
mod desktop;
#[path = "dashboard/details.rs"]
mod details;
#[path = "rail/dock.rs"]
mod dock;
#[path = "dashboard/drawer.rs"]
mod drawer;
#[path = "rail/icon_idle.rs"]
mod icon_idle;
mod input;
#[path = "dashboard/live.rs"]
mod live;
#[path = "render/paint.rs"]
mod paint;
#[path = "rail/pin.rs"]
mod pin;
#[path = "dashboard/popup.rs"]
mod popup;
#[path = "session/protocol.rs"]
mod protocol;
#[path = "status/providers.rs"]
mod providers;
#[path = "rail/rail_actions.rs"]
mod rail_actions;
#[path = "render/scale.rs"]
mod scale;
#[path = "render/screen.rs"]
mod screen;
#[path = "status/services.rs"]
mod services;
#[path = "render/sync.rs"]
mod sync;
#[path = "render/text.rs"]
mod text;
#[path = "status/toast.rs"]
mod toast;
#[path = "rail/widgets.rs"]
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
            state.sync_toasts(&mut content, &handle)?;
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
