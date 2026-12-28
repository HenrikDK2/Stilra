//! One pass of the product event loop: serve what woke it, then draw.

use super::wake;
use crate::{
    Parts, State, autostart, backend, config, ctl, handlers, input_devices, profile, session,
    socket, spawn, xwayland,
};

use std::{cell::RefCell, path::Path, sync::mpsc::Sender};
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
    pub(super) reload: &'r mut Option<config::Reload>,
    pub(super) kms_options: &'r mut backend::kms::Options,
    pub(super) startup: &'r mut Option<Sender<()>>,
    pub(super) devices: &'k Option<RefCell<backend::kms::devices::Devices>>,
    pub(super) poll: &'k Poll,
    pub(super) watchdog: &'k Option<StallWatchdog>,
    pub(super) kms: &'r mut Option<backend::kms::Session<'k>>,
    pub(super) hdr: &'r mut backend::kms::hdr_auto::Wake,
    pub(super) headless: &'r mut backend::headless::Events,
    pub(super) xserver: &'r mut Option<xwayland::Server>,
    pub(super) profile: &'r mut Option<profile::Control>,
    pub(super) control: &'r Option<ctl::Endpoint>,
    pub(super) screensaver: &'r mut Option<session::idle::screensaver::ScreenSaver>,
    pub(super) starts: &'r mut autostart::Autostart,
    pub(super) greeter: &'r mut Option<session::greeter::Greeter>,
    pub(super) latency: &'r mut session::latency::Latency,
}

/// What the events of one pass were.
struct Pass {
    /// Only input devices woke the loop.
    evdev_only: bool,
    /// Only pure internal maintenance timers fired with no client-facing work.
    maintenance_only: bool,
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
            evdev_only: !tokens.is_empty(),
            maintenance_only: !tokens.is_empty(),
            last_token: 0,
            x_sync: false,
        };

        for &token in tokens {
            pass.last_token = token;
            pass.x_sync = true;
            session::latency::phase(session::latency::HANDLER, token);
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
            pass.maintenance_only = false;
            pass.evdev_only = false;
        }

        self.settle(&pass)?;
        self.draw(&pass, serial, seq)?;

        Ok(Next::Go)
    }

    /// Serves one wakeup. Session services come first, then clients and devices.
    fn dispatch(&mut self, token: u64, pass: &mut Pass) -> Result<Next> {
        let evdev_only = std::mem::replace(&mut pass.evdev_only, false);
        let maintenance_only = std::mem::replace(&mut pass.maintenance_only, false);

        match token {
            profile::TOKEN => self
                .profile
                .as_mut()
                .unwrap()
                .dispatch(self.state, self.config_path)?,
            ctl::TOKEN if self.control.is_some() => self.serve_control()?,
            backend::kms::hdr_auto::TOKEN => self.hdr.fired()?,
            profile::BISECT_TIMER => self.profile.as_mut().unwrap().expire_bisect(self.state)?,
            token if wake::owned(token) => {
                if wake::serve(self.state, token, self.poll, self.refresh)? {
                    pass.maintenance_only = maintenance_only;
                }
            }
            autostart::TOKEN => self.starts.fired(self.state, self.name)?,
            session::idle::screensaver::TOKEN => {
                session::idle::screensaver::dispatch(self.screensaver, self.state, self.poll);
            }
            spawn::PORTAL_TOKEN => self.state.session.programs.portal_fired(self.handle),
            9 => return Ok(Next::Stop),
            8 => {
                let binding = self.state.seat.binding();
                self.reload.as_mut().unwrap().saved(binding)?;
            }
            config::RELOAD_TOKEN => self.apply_config()?,
            handlers::security_context::BASE..xwayland::LISTENER => {
                self.state.security_ready(token, self.handle)?;
            }
            xwayland::WIRE | xwayland::TRANSFER.. => {
                if let Some(x) = self.xserver {
                    x.update(self.state, self.poll, token)?;
                    pass.x_sync = false;
                }
            }
            xwayland::LISTENER => session::xwayland_listener(
                self.xserver.as_mut().unwrap(),
                self.poll,
                self.state,
                self.handle,
            ),
            xwayland::READY => self
                .xserver
                .as_mut()
                .unwrap()
                .ready(self.state, self.poll)?,
            _ => return self.dispatch_events(token, evdev_only, pass),
        }

        Ok(Next::Go)
    }

    /// Serves clients, signals and the backend's devices.
    fn dispatch_events(&mut self, token: u64, evdev_only: bool, pass: &mut Pass) -> Result<Next> {
        match token {
            5 => self.headless.tick(self.state, self.refresh)?,
            1 => socket::accept_clients(self.socket.unwrap(), self.state, self.handle)?,
            2 => {
                self.state.dispatch_clients(self.display)?;
                self.state.update_dnd(0);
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
            backend::kms::devices::TOKEN if self.devices.is_some() => {
                backend::kms::devices::dispatch(
                    self.devices.as_ref().unwrap(),
                    self.kms,
                    self.kms_options,
                    self.poll,
                    self.watchdog.as_ref().unwrap(),
                    self.state,
                )?;
            }
            token if input_devices::source::owns(token) => self.state.read_fake_input(token)?,
            token if self.kms.is_some() => {
                pass.evdev_only = evdev_only && backend::kms::is_evdev_token(token);
                self.kms.as_mut().unwrap().dispatch(token, self.state)?;
            }
            _ if self.devices.is_some() => {}
            token => self.headless.fake_event(token, self.poll, self.state)?,
        }

        Ok(Next::Go)
    }

    fn serve_control(&mut self) -> Result {
        self.control.as_ref().unwrap().serve(|line| {
            let kms = Parts::new(
                self.devices.as_ref(),
                self.kms,
                self.poll,
                self.watchdog.as_ref(),
            );
            let mut target = ctl::Live::new(self.state, self.kms_options, kms, self.config_path);
            ctl::run(&mut target, line).map_err(|refusal| refusal.0)
        })?;

        Ok(())
    }

    fn apply_config(&mut self) -> Result {
        let (terminal, launcher) = self.commands;
        let commands = |c: &wm_core::config::Config,
                        search: &mut stilra_desktop::ExecutableSearch| {
            config::commands(c, terminal, launcher, Some(search))
        };

        config::apply_saved(
            self.reload.as_mut().unwrap(),
            self.state,
            &commands,
            self.starts,
            self.xserver.as_mut(),
            (
                Parts::new(
                    self.devices.as_ref(),
                    self.kms,
                    self.poll,
                    self.watchdog.as_ref(),
                ),
                self.kms_options,
            ),
        )?;

        Ok(())
    }

    /// Follows up on the events before the frame is decided.
    fn settle(&mut self, pass: &Pass) -> Result {
        profile::Control::apply_toggle(self.profile.as_mut(), self.state);
        if pass.x_sync
            && !pass.maintenance_only
            && let Some(x) = self.xserver
        {
            x.update(self.state, self.poll, 0)?;
        }
        backend::kms::resume::step(
            (self.devices.as_ref(), self.poll, self.watchdog.as_ref()),
            self.kms,
            self.kms_options,
            self.state,
        )?;
        self.hdr.step(
            (self.devices, self.kms, self.poll, self.watchdog),
            (self.kms_options, self.state),
        );
        self.state.schedule_commits()?;

        Ok(())
    }

    fn draw(&mut self, pass: &Pass, serial: u32, seq: u64) -> Result {
        // PERF: skip `before_draw` and `flush_clients` on quiet maintenance or
        // pure coalesced-in-place evdev passes with no pending protocol work.
        let maintenance_quiet = pass.maintenance_only && self.state.maintenance_quiet(serial, seq);
        if !(maintenance_quiet || self.state.evdev_quiet(pass.evdev_only, serial, seq)) {
            self.state.before_draw(self.handle);
        }

        if self.state.has_fresh_gpu_capture() {
            self.state.flush_capture();
        }

        profile::Control::stall_next_frame(self.profile.as_mut(), self.state);
        session::latency::phase(session::latency::DRAW, pass.last_token);
        let input = self.state.pending_input(serial, self.display);
        backend::draw(
            (self.kms, self.headless),
            (self.state, self.poll),
            self.devices.is_some(),
            input,
        )?;
        profile::Control::flush_captures(self.profile.as_ref(), self.state);
        self.state.schedule_diagnostics();
        self.startup
            .take_if(|_| self.kms.as_ref().is_some_and(|active| active.presented()));
        self.state.flush_capture();
        self.headless.finish_dump(self.state)?;
        if self
            .state
            .needs_client_flush(serial, seq, pass.evdev_only, maintenance_quiet)
        {
            self.state.flush_client_events(self.display)?;
        }
        self.state.settle_shm();
        self.state.settle_fence_timer();
        self.state.watch_overdue_frames()?;
        stilra_sys::file_limit::restock();

        Ok(())
    }
}
