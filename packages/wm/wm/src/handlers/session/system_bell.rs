//! `xdg_system_bell_v1`: a client rings the system bell.
use crate::handlers::*;
use crate::trace::Event;
use std::os::fd::AsFd;
use stilra_sys::{event::Timer, time::monotonic_ns};
use wayland_protocols::xdg::system_bell::v1::server::xdg_system_bell_v1 as bell;
use wm_core::layout::Rect;

pub(crate) const TOKEN: u64 = (1 << 57) + 1;
pub(crate) const ALPHA: u8 = 48;

pub(crate) struct Flash {
    enabled: bool,
    timer: Option<Timer>,
    output: Option<u32>,
    pub(crate) duration_ns: u64,
}

impl Default for Flash {
    fn default() -> Self {
        Self {
            enabled: false,
            timer: None,
            output: None,
            duration_ns: 100_000_000,
        }
    }
}

impl State {
    pub(crate) fn configure_bell_flash(&mut self, enabled: bool) {
        if !enabled {
            self.clear_bell_flash();
        }

        self.bell_flash.enabled = enabled;
    }

    pub(crate) fn bell_flash_rect(&self) -> Option<Rect> {
        let id = self.bell_flash.output?;
        self.outputs
            .iter()
            .find(|output| output.id == id)
            .map(|output| output.canvas)
    }

    fn flash_bell(&mut self, surface: Option<u32>) -> std::io::Result<()> {
        if !self.bell_flash.enabled
            || self.session_lock.locked()
            || self.bell_flash.output.is_some()
        {
            return Ok(());
        }

        let monitor = surface
            .and_then(|id| self.surfaces.iter().find(|surface| surface.id == id))
            .and_then(|surface| surface.rect)
            .map_or_else(
                || self.model.focused_monitor(),
                |rect| {
                    self.output_at((
                        f64::from(rect.x + rect.w / 2),
                        f64::from(rect.y + rect.h / 2),
                    ))
                },
            );
        let Some(output) = self.outputs.get(monitor) else {
            return Ok(());
        };

        if self.bell_flash.timer.is_none() {
            let timer = Timer::new()?;
            self.dma_poll.watch(timer.as_fd(), TOKEN)?;
            self.bell_flash.timer = Some(timer);
        }

        let deadline = monotonic_ns().saturating_add(self.bell_flash.duration_ns);
        self.bell_flash.timer.as_ref().unwrap().set_at(deadline)?;
        let rect = output.canvas;
        self.bell_flash.output = Some(output.id);
        self.restore_frame_image();
        self.dirty.add(rect);

        Ok(())
    }

    pub(crate) fn clear_bell_flash(&mut self) {
        if let Some(rect) = self.bell_flash_rect() {
            self.dirty.add(rect);
        }

        self.bell_flash.output = None;
    }

    pub(crate) fn expire_overlay(&mut self, token: u64) -> std::io::Result<()> {
        if token != TOKEN {
            return self.expire_notice();
        }

        if let Some(timer) = &mut self.bell_flash.timer {
            timer.consume()?;
        }

        self.clear_bell_flash();

        Ok(())
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, bell::XdgSystemBellV1, _>(1, ());
}

global!(bell::XdgSystemBellV1);

requests!(
    bell::XdgSystemBellV1,
    (),
    |state, _object, req, _data, _init| {
        let bell::Request::Ring { surface } = req else {
            return;
        };

        let surface = surface.and_then(|surface| state.surface_mut(&surface).map(|s| s.id));
        state.trace.push(Event::Protocol(
            crate::handlers::protocol_trace::ProtocolEvent::Bell { surface },
        ));

        if let Err(error) = state.flash_bell(surface) {
            eprintln!("wm: bell flash failed: {error}");
        }

        if let Err(error) = state.programs.ring_bell() {
            eprintln!("wm: bell command failed: {error}");
        }
    }
);
