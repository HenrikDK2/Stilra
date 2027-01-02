//! One pass of the product event loop: serve what woke it, then draw.

use wm_dnd::dnd::DndState as _;
use wm_input_ops::input_devices::source::DeviceSourceState as _;
use wm_lifecycle::cleanup::LifecycleCleanupState as _;
use wm_render::animation::advance::AnimationAdvanceState as _;
mod frame;

use super::wake;
use crate::{Parts, State, backend, config, ctl, profile, session};
use wm_dispatch_base::security_context::security_ready;
use wm_xwayland_ops::host::XwmState;

use std::cell::RefCell;
use std::path::Path;
use std::sync::mpsc::Sender;
use stilra_sys::event::{Poll, StallWatchdog};
use wayland_server::{Display, DisplayHandle, ListeningSocket};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Everything the loop serves, borrowed from `run`, which drops it in its own order.
/// `'k` is what the KMS session borrows.
pub(super) struct Live<'r, 'k> {
    pub(super) state: &'r mut State,
    pub(super) display: &'r mut Display<State>,
    pub(super) handle: &'r mut DisplayHandle,
    pub(super) socket: Option<&'r ListeningSocket>,
    pub(super) name: &'r str,
    pub(super) refresh: u32,
    /// The commands from the command line: terminal and launcher.
    pub(super) commands: (&'r Option<String>, &'r Option<String>),
    pub(super) config_path: Option<&'r Path>,
    pub(super) reload: &'r mut Option<wm_boot::config_source::Reload>,
    pub(super) kms_options: &'r mut wm_kms::plan::Options,
    pub(super) startup: &'r mut Option<Sender<()>>,
    pub(super) devices: &'k Option<RefCell<wm_backend_kms::devices::Devices>>,
    pub(super) poll: &'k Poll,
    pub(super) watchdog: &'k Option<StallWatchdog>,
    pub(super) kms: &'r mut Option<backend::kms::Session<'k>>,
    pub(super) hdr: &'r mut wm_backend_display::hdr_auto::Wake,
    pub(super) headless: &'r mut wm_backend_loop::headless::Events,
    pub(super) xserver: &'r mut Option<wm_xwayland::Server>,
    pub(super) profile: &'r mut Option<profile::Control>,
    pub(super) control: &'r Option<wm_ctl::Endpoint>,
    pub(super) screensaver: &'r mut Option<wm_session::idle::screensaver::ScreenSaver>,
    pub(super) starts: &'r mut wm_capture_ops::autostart::Autostart,
    pub(super) greeter: &'r mut Option<wm_session_api::greeter::Greeter>,
    pub(super) latency: &'r mut wm_session_api::latency::Latency,
}

/// Single-source wakeup kind for fast-path passes; any mixed or general token yields `Other`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Any,
    Evdev,
    Maintenance,
    Callbacks,
    Other,
}

/// What the events of one pass were.
struct Pass {
    source: Source,
    last_token: u64,
    /// Xwayland still has to see this pass.
    x_sync: bool,
}

/// Whether the loop goes on after an event.
#[derive(PartialEq, Eq)]
enum Next {
    Go,
    Stop,
}

impl Live<'_, '_> {
    /// Passes until the session ends.
    pub(super) fn serve(&mut self) -> Result {
        let mut batch = [0u64; 64];

        while !self.state.session.exit {
            let count = self.wait(&mut batch)?;

            if self.pass(&batch[..count])? == Next::Stop {
                break;
            }
        }

        Ok(())
    }

    fn wait(&mut self, batch: &mut [u64]) -> Result<usize> {
        self.latency.tick();
        let repaint_wait = self
            .kms
            .as_ref()
            .and_then(|session| session.profile_wait(self.state));
        // PERF: park `profile-resources` when the compositor blocks idle with no
        // pending damage or animations, and wake it as soon as an event arrives.
        if self.state.dirty.is_empty() && !self.state.any_animation_active() {
            profile::Control::set_idle(true);
        }

        let count = backend::wait_batch(
            self.headless,
            self.devices.as_ref(),
            self.watchdog.as_ref(),
            self.poll,
            batch,
        )?;
        profile::Control::set_idle(false);
        drop(repaint_wait);

        Ok(count)
    }

    fn pass(&mut self, tokens: &[u64]) -> Result<Next> {
        let serial = self.state.serial;
        let seq = self.state.clock.seq;
        self.state.pointer.motion.clear_coalesced_in_place();
        let mut pass = Pass {
            source: if tokens.is_empty() {
                Source::Other
            } else {
                Source::Any
            },
            last_token: 0,
            x_sync: false,
        };

        for &token in tokens {
            pass.last_token = token;
            pass.x_sync = true;
            wm_session_api::latency::phase(wm_session_api::latency::HANDLER, token);
            let handler = stilra_trace::profile::span!("event-handler", [token, 0, 0, 0]);
            let wake_began = stilra_sys::event::handler_start();

            if self.dispatch(token, &mut pass)? == Next::Stop {
                return Ok(Next::Stop);
            }

            drop(handler);
            stilra_sys::event::handler_done(token, wake_began);
            if self.state.session.exit {
                break;
            }
        }

        if self.state.sync.scheduler.queued {
            pass.source = Source::Other;
        }

        self.settle(&pass, serial, seq)?;
        self.draw(&pass, serial, seq)?;

        Ok(Next::Go)
    }

    /// Serves one wakeup. Session services come first, then clients and devices.
    fn dispatch(&mut self, token: u64, pass: &mut Pass) -> Result<Next> {
        let prior = std::mem::replace(&mut pass.source, Source::Other);

        match token {
            wm_profile_glue::control::TOKEN => self
                .profile
                .as_mut()
                .ok_or("no profile control for its token")?
                .dispatch(self.state, self.config_path)?,
            wm_ctl::TOKEN if self.control.is_some() => self.serve_control()?,
            wm_backend_display::hdr_auto::TOKEN => self.hdr.fired()?,
            wm_profile_glue::control::BISECT_TIMER => self
                .profile
                .as_mut()
                .ok_or("no profile control for its token")?
                .expire_bisect(self.state)?,
            token if wake::owned(token) => {
                if wake::serve(self.state, token, self.poll, self.refresh)?
                    && matches!(prior, Source::Any | Source::Maintenance)
                {
                    pass.source = Source::Maintenance;
                }
            }
            wm_capture_ops::autostart::TOKEN => self.starts.fired(self.state, self.name)?,
            wm_session::idle::screensaver::TOKEN => {
                session::idle::screensaver::dispatch(self.screensaver, self.state, self.poll);
            }
            wm_session::spawn::PORTAL_TOKEN => {
                self.state.session.programs.portal_fired(self.handle)
            }
            9 => return Ok(Next::Stop),
            8 => {
                let binding = self.state.seat.binding();
                self.reload
                    .as_mut()
                    .ok_or("no config watcher for its token")?
                    .saved(binding)?;
            }
            wm_boot::config_source::RELOAD_TOKEN => self.apply_config()?,
            wm_dispatch_base::security_context::BASE..wm_xwayland::LISTENER => {
                security_ready(self.state, token, self.handle)?;
            }
            wm_xwayland::WIRE | wm_xwayland::TRANSFER.. => {
                if let Some(x) = self.xserver {
                    x.update(&mut XwmState(self.state), self.poll, token)?;
                    pass.x_sync = false;
                }
            }
            wm_xwayland::LISTENER => session::xwayland_listener(
                self.xserver.as_mut().ok_or("no X server for its token")?,
                self.poll,
                self.state,
                self.handle,
            ),
            wm_xwayland::READY => self
                .xserver
                .as_mut()
                .ok_or("no X server for its token")?
                .ready(&mut XwmState(self.state), self.poll)?,
            _ => return self.dispatch_events(token, prior, pass),
        }

        Ok(Next::Go)
    }

    /// Serves clients, signals and the backend's devices.
    fn dispatch_events(&mut self, token: u64, prior: Source, pass: &mut Pass) -> Result<Next> {
        match token {
            5 => self.headless.tick(self.state, self.refresh)?,
            1 => wm_ops_base::session::socket::accept_clients(
                self.socket.ok_or("no Wayland socket for its token")?,
                self.state,
                self.handle,
            )?,
            2 => {
                self.state.dispatch_clients(self.display)?;
                if !self.state.update_dnd(0)
                    && self.state.cleanup.callbacks_only
                    && matches!(prior, Source::Any | Source::Callbacks)
                {
                    pass.source = Source::Callbacks;
                }
            }
            3 => {
                let ended = session::signal(
                    self.state,
                    self.poll,
                    self.greeter,
                    self.xserver,
                    self.headless,
                    self.devices.is_none(),
                )?;

                if ended {
                    return Ok(Next::Stop);
                }
            }
            wm_backend_kms::devices::TOKEN if self.devices.is_some() => {
                wm_backend_loop::console::dispatch(
                    self.devices
                        .as_ref()
                        .ok_or("no session devices for their token")?,
                    self.kms,
                    self.kms_options,
                    self.poll,
                    self.watchdog
                        .as_ref()
                        .ok_or("no watchdog beside the session devices")?,
                    self.state,
                )?;
            }
            token if wm_input_ops::input_devices::source::owns(token) => {
                self.state.read_fake_input(token)?
            }
            token if self.kms.is_some() => {
                if matches!(prior, Source::Any | Source::Evdev)
                    && backend::kms::is_evdev_token(token)
                {
                    pass.source = Source::Evdev;
                }

                wm_backend_loop::dispatch::on_token(
                    self.kms.as_mut().ok_or("no KMS session for its token")?,
                    token,
                    self.state,
                )?;
            }
            _ if self.devices.is_some() => {}
            token => self.headless.fake_event(token, self.poll, self.state)?,
        }

        Ok(Next::Go)
    }

    fn serve_control(&mut self) -> Result {
        self.control
            .as_ref()
            .ok_or("no control socket for its token")?
            .serve(|line| {
                let kms = Parts::new(
                    self.devices.as_ref(),
                    self.kms,
                    self.poll,
                    self.watchdog.as_ref(),
                );
                let mut target =
                    ctl::Live::new(self.state, self.kms_options, kms, self.config_path);
                wm_ctl::run(&mut target, line).map_err(|refusal| refusal.0)
            })?;

        Ok(())
    }

    fn apply_config(&mut self) -> Result {
        let (terminal, launcher) = self.commands;
        let commands = |c: &wm_core::config::Config,
                        search: &mut stilra_desktop::ExecutableSearch| {
            config::commands(c, terminal, launcher, Some(search))
        };

        let mut parts = Parts::new(
            self.devices.as_ref(),
            self.kms,
            self.poll,
            self.watchdog.as_ref(),
        );
        let options = &mut *self.kms_options;

        config::apply_saved(
            self.reload
                .as_mut()
                .ok_or("no config watcher for its token")?,
            self.state,
            &commands,
            self.starts,
            self.xserver.as_mut(),
            &mut |state, config| {
                if let Some(parts) = &mut parts {
                    wm_backend_display::hdr_switch::reload(parts, options, state, config);
                }
            },
        )?;

        Ok(())
    }
}
