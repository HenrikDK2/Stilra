#![forbid(unsafe_code)]
mod blur;
mod buffer;
mod clock;
mod config;
mod damage;
mod desktop;
mod details;
mod dock;
mod drawer;
mod input;
mod paint;
mod popup;
mod protocol;
mod providers;
mod screen;
mod services;
mod shadow;
mod text;
mod theme;
mod widgets;

use clock::{ClockReading, ClockSource};
use providers::Status;
use screen::Screen;
use std::{collections::BTreeMap, error::Error, os::fd::AsFd};
use text::Text;
use wayland_client::{
    Connection,
    protocol::{
        wl_compositor::WlCompositor, wl_keyboard::WlKeyboard, wl_pointer::WlPointer,
        wl_seat::WlSeat, wl_shm::WlShm,
    },
};

use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1;
use wm_sys::{
    event::{Poll, Signals, Timer},
    inotify::Watch,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
#[derive(Default)]
struct State {
    blur: blur::Blur,
    desktop: desktop::Desktop,
    compositor: Option<WlCompositor>,
    shell: Option<ZwlrLayerShellV1>,
    xdg: Option<wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase>,
    shm: Option<WlShm>,
    screens: BTreeMap<u32, Screen>,
    seat: Option<WlSeat>,
    seat_name: Option<u32>,
    pointer: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
    pointer_output: Option<u32>,
    keyboard_output: Option<u32>,
    keymap: Option<shared_keymap::Keymap>,
    modifiers: shared_keymap::ModifierState,
    pointer_popup: bool,
}

struct Content {
    services: services::Services,
    config: config::Config,
    clock: ClockReading,
    text: Text,
    icons: shared_icons::Icons,
    measure: bool,
    profile: bool,
}

const WAYLAND: u64 = 1;
const TERMINATE: u64 = 2;
const CONFIG: u64 = 3;
const MINUTE: u64 = 4;

impl Content {
    fn timed<T>(&mut self, stage: &str, operation: impl FnOnce(&mut Self) -> T) -> T {
        let start = self.profile.then(std::time::Instant::now);
        let result = operation(self);

        if let Some(start) = start {
            eprintln!("profile {stage} {}", start.elapsed().as_nanos());
        }

        result
    }

    fn rail(&self, height: i32, desktop: &desktop::Desktop) -> widgets::Rail {
        widgets::Rail::new(height, &self.config, desktop, desktop, &self.services)
    }

    /// Starts an empty icon cache when the configured theme changes.
    fn use_icon_theme(&mut self, theme: &str) {
        if theme != self.config.icon_theme {
            self.icons = shared_icons::Icons::new(theme);
        }
    }
}

impl State {
    /// Applies a reloaded config: icon theme, fonts, then per-screen damage.
    fn apply_config(&mut self, content: &mut Content, next: config::Config) {
        content.use_icon_theme(&next.icon_theme);

        if next == content.config {
            return;
        }

        if next.font != content.config.font || next.mono != content.config.mono {
            content.text = Text::new(&next);
        }

        for screen in self.screens.values_mut() {
            screen.reload(&next, &content.config)
        }

        content.config = next;
    }

    fn apply_commands(&mut self, services: &mut services::Services, poll: &Poll) {
        let mut changed = false;

        for screen in self.screens.values_mut() {
            for command in screen.commands.drain(..) {
                match services.command(poll, command) {
                    Ok(()) => changed = true,
                    Err(error) => eprintln!("panel control: {error}"),
                }
            }
        }

        if changed {
            self.update_status(services);
        }
    }

    fn service_event(&mut self, content: &mut Content, poll: &Poll, token: u64) -> Result<()> {
        if content.timed("dispatch", |content| content.services.dispatch(poll, token))? {
            self.update_status(&content.services);
        }

        Ok(())
    }

    /// Advances the queued icon loads by one bounded step on an idle turn; repaints the
    /// dock widgets showing an icon once it is cached.
    fn load_icon(&mut self, content: &mut Content) {
        let start = std::time::Instant::now();
        let finished = content.icons.load_next();
        let elapsed = start.elapsed();

        let loaded = finished.as_ref().and_then(Option::as_ref);

        if let Some(app_id) = loaded {
            for screen in self.screens.values_mut() {
                screen.invalidate_dock(&content.config.dock, app_id);
            }
        }

        // Entries, retained bytes, whether a repaint follows, and the step time in ns;
        // printed when an icon finishes. Every step prints its own time.
        if content.measure {
            eprintln!("icon-step {}", elapsed.as_nanos());

            if finished.is_some() {
                eprintln!(
                    "icon-cache {} {} {} {}",
                    content.icons.entries(),
                    content.icons.retained_bytes(),
                    u8::from(loaded.is_some()),
                    elapsed.as_nanos()
                );
            }
        }
    }

    fn update_status(&mut self, services: &services::Services) {
        let indicators = services.indicators();
        let title = services.track_title();

        for screen in self.screens.values_mut() {
            screen.refresh_details(services, true);

            if let Some(popup) = &mut screen.popup {
                popup.update_status(services);
            }

            if let Some(rail) = &mut screen.rail {
                rail.update_status(indicators, title, |index| screen.dirty[index] = true);
            }

            screen.update_controls(services, &indicators);
        }
    }
}

fn run() -> Result<()> {
    let path = config::path()?;
    let mut watch = path.as_deref().map(Watch::new).transpose()?;
    let config = config::load(path.as_deref());
    let mut timer = Timer::new()?;
    let poll = Poll::new()?;
    let services = services::Services::new(&poll)?;
    let mut content = Content {
        text: Text::new(&config),
        icons: shared_icons::Icons::new(&config.icon_theme),
        config,
        clock: services.system.clock.arm_minute(&timer)?,
        services,
        measure: std::env::var_os("WM_PANEL_MEASURE").is_some(),
        profile: std::env::var_os("WM_PANEL_PROFILE").is_some(),
    };

    let signals = Signals::new()?;
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let handle = queue.handle();
    let _registry = connection.display().get_registry(&handle, ());
    let mut state = State::default();
    queue.roundtrip(&mut state)?;
    let compositor = state.compositor.clone().ok_or("missing wl_compositor")?;
    let shell = state.shell.clone().ok_or("missing layer shell")?;
    let shm = state.shm.clone().ok_or("missing wl_shm")?;
    poll.watch(timer.as_fd(), MINUTE)?;
    poll.watch(connection.as_fd(), WAYLAND)?;
    poll.watch(signals.termination.as_fd(), TERMINATE)?;

    if let Some(w) = &watch {
        poll.watch(w.as_fd(), CONFIG)?
    }

    loop {
        queue.dispatch_pending(&mut state)?;
        state.apply_commands(&mut content.services, &poll);

        for (&id, screen) in &mut state.screens {
            screen.refresh_details(&content.services, false);

            if screen.surface.is_none() {
                screen.create(id, &compositor, &shell, &handle)
            }

            if state.desktop.changed
                && let Some(rail) = &mut screen.rail
            {
                rail.update_desktop(&content.config, &state.desktop, &mut screen.dirty);
            }

            screen.sync_blur(&state.blur, &compositor, &handle);
            screen.paint(id, &shm, &handle, &mut content, &state.desktop)?;
            screen.update_popup(id, &state.xdg, &compositor, &handle);

            if let Some(popup) = &mut screen.popup {
                let data = details::DetailData {
                    desktop: &state.desktop,
                    options: &screen.options,
                };

                popup.paint(&shm, &handle, &mut content, data, screen.scale)?;
            }
        }

        state.desktop.changed = false;
        connection.flush()?;
        let Some(guard) = queue.prepare_read() else {
            continue;
        };

        // Queued icon loads run when nothing else is ready; otherwise sleep until woken.
        let ready = if content.icons.has_pending() {
            poll.try_wait()?
        } else {
            Some(poll.wait()?)
        };

        match ready {
            None => {
                drop(guard);
                state.load_icon(&mut content);
            }
            Some(WAYLAND) => match guard.read() {
                Ok(_) => (),
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            },
            Some(TERMINATE) => break,
            Some(CONFIG) => {
                drop(guard);

                if watch.as_mut().unwrap().changed()? {
                    state.apply_config(&mut content, config::load(path.as_deref()));
                }
            }
            Some(MINUTE) => {
                drop(guard);
                timer.consume()?;
                let old_date = content.clock.local_date;
                content.clock = content.services.system.clock.arm_minute(&timer)?;

                for screen in state.screens.values_mut() {
                    screen.invalidate_clock(old_date != content.clock.local_date);
                }
            }
            Some(token) => {
                drop(guard);

                state.service_event(&mut content, &poll, token)?;
            }
        }
    }

    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("panel: {error}");
        std::process::exit(1)
    }
}
