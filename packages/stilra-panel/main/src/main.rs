//! Layer-shell panel binary.
#![forbid(unsafe_code)]
#[path = "rail/app_menu.rs"]
mod app_menu;
#[path = "rail/app_tip.rs"]
mod app_tip;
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
#[path = "rail/drop.rs"]
mod dock_drop;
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
#[path = "rail/previews.rs"]
mod previews;
mod property;
#[path = "session/protocol.rs"]
mod protocol;
#[path = "status/providers.rs"]
mod providers;
#[path = "rail/rail_actions.rs"]
mod rail_actions;
#[path = "dashboard/resources.rs"]
mod resources;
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
#[path = "rail/tray.rs"]
mod tray;
#[path = "rail/widgets.rs"]
mod widgets;
mod zerotier;

use content::Content;
use protocol::State;
use screen::Screen;
use std::{cell::RefCell, path::Path, time::Duration};
use stilra_app::{MinuteClock, Runtime, ServiceHandle};
use stilra_sys::event::Signals;

type Result<T> = std::io::Result<T>;

fn run() -> Result<()> {
    let explicit = config::explicit_path().map_err(std::io::Error::other)?;
    let (path, config) = config::startup(explicit.as_deref());
    let config_path = path.as_deref();
    stilra_log::info!("startup", config = path, "panel configuration");
    let timer = MinuteClock::new()?;
    let content = RefCell::new(Content::new(config, &timer)?);

    let signals = Signals::new()?;
    let icon_worker = stilra_icons::ProcessIcons::new(stilra_desktop::icon_lookup())?;
    let sample_memory = |_: &State| content.borrow().sample_memory();
    let (mut runtime, globals) = Runtime::connect_profiled(sample_memory)?;
    let handle = runtime.queue();
    let dock_launches = State::watch_dock_launches(&mut runtime)?;
    let resource_view = resources::Resources::watch(&mut runtime)?;
    let mut state = State::new(&globals, &handle, dock_launches)?;
    state.watch_zerotier(&mut runtime)?;
    runtime.on_fonts_ready(|state: &mut State| {
        for (_, screen) in state.screens.iter_mut() {
            screen.fonts_changed();
        }
    })?;

    state.setup_reply_field(&mut runtime, &content.borrow().config)?;
    state.setup_dock_drop(&mut runtime, &globals)?;
    runtime.roundtrip(&mut state)?;
    let events = runtime.attach(
        services::ServiceEvents(&content),
        |state: &mut State, ()| {
            state.sync_service_events(&content.borrow());
            Ok(())
        },
    )?;
    runtime.on_readable(&signals.termination, |_, _| Ok(false))?;
    watch_icons(&mut runtime, &content, &icon_worker)?;
    runtime.on_readable(timer, |state, timer| {
        let mut content = content.borrow_mut();
        content.clock = timer.tick(&content.services.system.clock)?;
        state.minute_tick(&mut content);
        Ok(true)
    })?;
    let tooltip = runtime.after(Duration::ZERO, |state| {
        state.show_tooltips(&content.borrow());
        Ok(())
    })?;
    tooltip.cancel()?;

    watch_config(&mut runtime, config_path, events.clone())?;
    watch_applications(&mut runtime, &content)?;

    runtime.run_with_idle(
        &mut state,
        |state| {
            state.update_panel_status(&mut content.borrow_mut().services);
            if let Some(text) = state.take_zerotier_notice() {
                content.borrow_mut().services.notify_zerotier(&text);
            }
            let submenu = state.menu_submenu_deadline(stilra_wlclient::monotonic_ns());

            if state
                .screens
                .iter()
                .any(|(_, screen)| !screen.commands.is_empty() || !screen.tray_commands.is_empty())
            {
                events.command(|source| {
                    state.apply_commands(&mut source.0.borrow_mut().services);
                    Ok(())
                })?;
            }

            let monotonic_now_ns = stilra_wlclient::monotonic_ns();
            let network = network_deadline(&events, monotonic_now_ns)?;
            let mut content = content.borrow_mut();
            let preview = state.preview_hover_deadline(monotonic_now_ns);
            let scroll = state.preview_scroll_deadline(monotonic_now_ns);
            state.prune_tray_menu(content.services.tray.as_mut());
            state.apply_rail_actions(&mut content, path.as_deref(), &signals);
            state.arm_tooltip(&tooltip)?;
            let drop = state.advance_dock_drop(&mut content, path.as_deref(), monotonic_now_ns);
            state.sync_desktop(&mut content, &icon_worker);
            let media = state.media_deadline(&content.services, monotonic_now_ns);
            let properties = state.property_deadline(monotonic_now_ns);
            let caret = state.reply_caret_deadline(monotonic_now_ns);
            state.refresh_resources(&resource_view)?;
            state.sync_screens(&mut content, &handle)?;
            state.report_icons_idle(&mut content);
            state.desktop.changed = false;
            state.live.changed = false;

            let monotonic_deadline_ns = preview
                .into_iter()
                .chain(state.desktop.launches.wakeup_ns())
                .chain(submenu)
                .chain(scroll)
                .chain(drop)
                .chain(media)
                .chain(caret)
                .chain(properties)
                .chain(network)
                .min();
            Ok((monotonic_deadline_ns, content.icons.has_pending()))
        },
        |state| {
            let mut content = content.borrow_mut();
            state.load_icon(&mut content);
            Ok(())
        },
    )?;

    Ok(())
}

/// React to pending failures once, refreshing session-bus write interest only on delivery.
fn network_deadline(
    events: &ServiceHandle<services::ServiceEvents<'_>>,
    now: u64,
) -> Result<Option<u64>> {
    let deadline = events.state(|source| source.0.borrow().services.system.network_deadline());
    if deadline.is_some_and(|at| at <= now) {
        return events.command(|source| {
            let mut content = source.0.borrow_mut();
            content.services.notify_network(now);
            Ok(content.services.system.network_deadline())
        });
    }
    Ok(deadline)
}

fn watch_icons<'a>(
    runtime: &mut Runtime<'a, State>,
    content: &'a RefCell<Content>,
    icon_worker: &'a stilra_icons::ProcessIcons,
) -> Result<()> {
    runtime.on_readable(icon_worker, |state, worker| {
        let mut content = content.borrow_mut();
        let Content {
            icons, services, ..
        } = &mut *content;
        worker.complete(icons, |id| {
            state.desktop.changed = true;
            state.desktop.window_icons.changed = true;

            for (_, screen) in state.screens.iter_mut() {
                screen.invalidate_app_icon(id);
                screen.invalidate_tray_icon(id, services.tray.as_ref());
            }
        });
        Ok(true)
    })?;
    Ok(())
}

fn watch_config<'a>(
    runtime: &mut Runtime<'a, State>,
    path: Option<&'a Path>,
    events: ServiceHandle<services::ServiceEvents<'a>>,
) -> Result<()> {
    let Some(path) = path else {
        return Ok(());
    };

    let watch = stilra_config::WatchedConfig::open_writeback(path)?;
    runtime.on_readable(watch, move |state, watch| {
        if let Some(next) = watch.on_ready(|path| config::load(Some(path)))? {
            events.command(|source| {
                let mut content = source.0.borrow_mut();
                state.apply_config(&mut content, next);
                state.sync_tray(&content);
                Ok(())
            })?;
        }

        Ok(true)
    })?;
    Ok(())
}

fn watch_applications<'a>(
    runtime: &mut Runtime<'a, State>,
    content: &'a RefCell<Content>,
) -> Result<()> {
    runtime.watch_directories(&stilra_desktop::application_dirs(), |state| {
        let mut content = content.borrow_mut();
        content.dock.reload();
        state.desktop.window_icons.changed = true;
        state.desktop.changed = true;

        // Flows wait for this line: earlier repaints are not this reload's.
        if content.measure {
            stilra_log::info!("app", "applications reloaded");
        }

        Ok(())
    })
}

/// Off, this is the system allocator plus one relaxed load; profiling turns sampling on.
#[global_allocator]
static ALLOCATOR: stilra_sys_profiling::heap_profile::SamplingAllocator =
    stilra_sys_profiling::heap_profile::SamplingAllocator;

fn main() {
    // PERF: cap glibc malloc arenas before worker threads allocate so malloc_trim reclaims RSS.
    stilra_sys::memory::tune_heap(2);
    let _logs = stilra_log::init("panel");

    stilra_app::command("panel", run);
}
