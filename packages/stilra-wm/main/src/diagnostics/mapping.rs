use crate::state::{State, Surface};
use stilra_sys::{event::Timer, time::monotonic_ns};
use wayland_server::Resource;

pub(crate) const MAP_TIMEOUT: u64 = 17;
const TIMEOUT_NS: u64 = 5_000_000_000;

#[derive(Default)]
pub(crate) struct SurfaceLog {
    committed: bool,
    deadline: Option<u64>,
}

#[derive(Default)]
pub(crate) struct Mapping {
    timer: Option<Timer>,
    armed: Option<u64>,
    changed: bool,
}

impl Mapping {
    pub(super) fn reschedule(&mut self) {
        self.changed = true;
    }
}

impl Surface {
    fn log_role(&self, message: &str) {
        stilra_log::info!(
            "surface",
            surface = self.id,
            client = self.obj.client().map(|client| client.id()),
            role = if self.top.is_some() {
                "toplevel"
            } else {
                "layer"
            },
            app_id = self.app_id.as_deref(),
            namespace = self.layer_namespace,
            "{message}"
        );
    }

    pub(crate) fn log_first_map(&mut self, mapping: &mut Mapping) {
        self.cancel_map_timeout(mapping);

        if self.map_generation == 1 && (self.top.is_some() || self.layer.is_some()) {
            self.log_role("first map");

            if self.layer_namespace == "wallpaper" {
                stilra_log::info!(
                    "surface",
                    surface = self.id,
                    output = self.output,
                    lazy = self.lazy,
                    ten_bit = self.ten_bit,
                    solid = self.solid_pixel.is_some(),
                    committed_buffer = self.has_committed_buffer,
                    "wallpaper surface state"
                );
            }
        }
    }

    pub(crate) fn cancel_map_timeout(&mut self, mapping: &mut Mapping) {
        mapping.changed |= self.log.deadline.take().is_some();
    }
}

impl State {
    pub(crate) fn log_first_commit(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];

        if surface.log.committed || (surface.top.is_none() && surface.layer.is_none()) {
            return;
        }

        surface.log.committed = true;
        surface.log_role("first commit");

        if surface.top.is_some() && stilra_log::enabled(stilra_log::Level::Warn, "surface") {
            let delay = TIMEOUT_NS / u64::from(self.diagnostics.time_scale);
            surface.log.deadline = Some(monotonic_ns() + delay);
            self.diagnostics.mapping.changed = true;
        }
    }

    pub(crate) fn schedule_diagnostics(&mut self) {
        if let Err(error) = self.refresh_map_timeout() {
            stilra_log::warn!("surface", "cannot schedule diagnostics: {error}");
        }
    }

    fn refresh_map_timeout(&mut self) -> std::io::Result<()> {
        let mapping = &mut self.diagnostics.mapping;

        if !std::mem::take(&mut mapping.changed) {
            return Ok(());
        }

        let deadline = self
            .surfaces
            .iter()
            .filter_map(|s| s.log.deadline)
            .chain(self.diagnostics.frames.deadline())
            .min();

        if deadline != mapping.armed {
            if mapping.timer.is_none() {
                mapping.timer = Some(Timer::registered(&self.sync.poll, MAP_TIMEOUT)?);
            }

            mapping
                .timer
                .as_ref()
                .unwrap()
                .set_at(deadline.unwrap_or(0))?;
            mapping.armed = deadline;
        }

        Ok(())
    }

    pub(crate) fn map_timeout(&mut self) -> std::io::Result<()> {
        let mapping = &mut self.diagnostics.mapping;
        if !mapping.timer.as_ref().unwrap().expired()? {
            return Ok(());
        }
        mapping.armed = None;
        mapping.changed = true;
        let now = monotonic_ns();
        self.diagnostics.frames.expire(now);

        for surface in &mut self.surfaces {
            if surface.log.deadline.is_some_and(|deadline| deadline <= now) {
                surface.log.deadline = None;
                stilra_log::warn!(
                    "surface",
                    surface = surface.id,
                    client = surface.obj.client().map(|client| client.id()),
                    app_id = surface.app_id.as_deref(),
                    timeout_s = TIMEOUT_NS / 1_000_000_000,
                    "toplevel still unmapped after first commit"
                );
            }
        }

        Ok(())
    }
}
