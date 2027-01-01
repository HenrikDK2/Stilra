//! Dead protocol buffers may still carry a current, pending or queued image.
use super::{Imports, Surface, WlBuffer};
use crate::render::gpu::retention::surface_shown;
use crate::state::State as WmState;
use std::collections::HashMap;
use wayland_server::Resource;
use wm_buffer::dmabuf::yuv::conversion::Key;

/// Compose frames an unheld live imported GPU texture may stay cached while idle.
const IDLE_FRAMES: u64 = 64;
/// Monotonic idle bound (2 s) so off-workspace and idle swapchain imports evict at low/0 FPS.
const IDLE_NS: u64 = 2_000_000_000;
/// Maximum unheld live GPU texture imports retained across compose frames.
const MAX_UNHELD_IMPORTS: usize = 8;
/// Separate cap for failed-import (`None`) sentinels so they cannot evict GPU textures.
const MAX_UNHELD_FAILED: usize = 64;

pub(super) use wm_gpu_model::dmabuf::Ages as State;

#[cfg(feature = "unit-tests")]
mod tests;

/// Whether any surface still references `buffer` in a current, staged, queued, or cached slot.
fn attached(surfaces: &[Surface], buffer: &WlBuffer) -> bool {
    surfaces.iter().any(|surface| {
        surface.staged.buffer.as_set() == Some(buffer)
            || surface.dma.holds(buffer)
            || surface.sub.as_ref().is_some_and(|sub| sub.caches(buffer))
    })
}

/// Whether `buffer` must stay imported in Vulkan VRAM right now: pending/queued/cached
/// commits that have not applied yet, or `dma.current` on a shown/captured/overview surface.
/// Off-workspace `dma.current` releases its GPU import while keeping `WlBuffer` for re-import.
fn held(state: &WmState, buffer: &WlBuffer) -> bool {
    state.surfaces.iter().any(|surface| {
        surface.staged.buffer.as_set() == Some(buffer)
            || surface.dma.queues(buffer)
            || surface.sub.as_ref().is_some_and(|sub| sub.caches(buffer))
            || (surface.dma.current.as_ref() == Some(buffer) && surface_shown(state, surface))
    })
}

fn evict_excess<T>(
    buffers: &mut HashMap<WlBuffer, (Option<T>, Option<Key>)>,
    retention: &State,
    state: &WmState,
    imported: bool,
    cap: usize,
) {
    let count = buffers
        .iter()
        .filter(|(buffer, (texture, _))| texture.is_some() == imported && !held(state, buffer))
        .count();
    if count <= cap {
        return;
    }

    let mut unheld: Vec<((u64, u64), WlBuffer)> = buffers
        .iter()
        .filter(|(buffer, (texture, _))| texture.is_some() == imported && !held(state, buffer))
        .map(|(buffer, _)| {
            let last = retention.last_used.get(buffer).copied().unwrap_or((0, 0));
            (last, buffer.clone())
        })
        .collect();
    unheld.sort_unstable_by_key(|&(last, _)| last);
    let drop_count = unheld.len() - cap;
    for (_, buffer) in &unheld[..drop_count] {
        buffers.remove(buffer);
    }
}

fn purge_map<T>(
    buffers: &mut HashMap<WlBuffer, (Option<T>, Option<Key>)>,
    retention: &mut State,
    state: &WmState,
    now: u64,
    advance_tick: bool,
) {
    if advance_tick {
        retention.tick = retention.tick.saturating_add(1);
    }
    let tick = retention.tick;

    buffers.retain(|buffer, (texture, _)| {
        if held(state, buffer) {
            retention.last_used.insert(buffer.clone(), (tick, now));
            return true;
        }

        if !buffer.is_alive() {
            return texture.is_none() && attached(&state.surfaces, buffer);
        }

        let (last_tick, last_ns) = *retention
            .last_used
            .entry(buffer.clone())
            .or_insert_with(|| (tick.saturating_sub(1), now));
        let expired = texture.is_some()
            && ((advance_tick && tick.saturating_sub(last_tick) >= IDLE_FRAMES)
                || now.saturating_sub(last_ns) >= IDLE_NS);
        !expired
    });

    if advance_tick {
        evict_excess(buffers, retention, state, true, MAX_UNHELD_IMPORTS);
        evict_excess(buffers, retention, state, false, MAX_UNHELD_FAILED);
    }

    retention
        .last_used
        .retain(|buffer, _| buffers.contains_key(buffer));
    retention
        .destroyed
        .retain(|buffer| buffers.contains_key(buffer));
}

fn next_expiry<T>(
    buffers: &HashMap<WlBuffer, (Option<T>, Option<Key>)>,
    retention: &State,
    state: &WmState,
    now: u64,
) -> Option<u64> {
    buffers
        .iter()
        .filter(|(buffer, (texture, _))| texture.is_some() && !held(state, buffer))
        .map(|(buffer, _)| {
            if !buffer.is_alive() {
                return now;
            }

            let last_ns = retention.last_used.get(buffer).map_or(now, |&(_, ns)| ns);
            last_ns.saturating_add(IDLE_NS)
        })
        .min()
}

pub(in crate::render::gpu) trait ImportsRetention {
    fn touch(&mut self, buffer: &WlBuffer, now: u64);
    fn note_import(&mut self, buffer: &WlBuffer, now: u64);
    /// Keep active client swapchain imports while bounding idle and off-workspace VRAM retention.
    /// Submitted frames own a separate reference until device-confirmed completion.
    fn purge(&mut self, state: &WmState, now: u64);
    /// Evicts unheld/off-workspace imports past `IDLE_NS` while idle at 0 FPS and returns
    /// the remaining wait until the next unheld import expires, if any.
    fn purge_idle(&mut self, state: &WmState, now: u64) -> Option<u64>;
    /// Earliest monotonic deadline when an unheld/off-workspace import can be evicted.
    fn next_idle_deadline(&self, state: &WmState, now: u64) -> Option<u64>;
    fn destroyed(&mut self, buffer: &WlBuffer);
    /// Event cleanup visits only dead imports that could not be freed at destruction.
    fn reap_destroyed(&mut self, surfaces: &[Surface]);
}

impl ImportsRetention for Imports {
    fn touch(&mut self, buffer: &WlBuffer, now: u64) {
        self.retention
            .last_used
            .insert(buffer.clone(), (self.retention.tick, now));
    }

    fn note_import(&mut self, buffer: &WlBuffer, now: u64) {
        self.touch(buffer, now);
        if !buffer.is_alive() {
            self.destroyed(buffer);
        }
    }

    fn purge(&mut self, state: &WmState, now: u64) {
        purge_map(&mut self.buffers, &mut self.retention, state, now, true);
    }

    fn purge_idle(&mut self, state: &WmState, now: u64) -> Option<u64> {
        if self.buffers.is_empty() {
            return None;
        }

        purge_map(&mut self.buffers, &mut self.retention, state, now, false);
        next_expiry(&self.buffers, &self.retention, state, now)
            .map(|deadline| deadline.saturating_sub(now))
    }

    fn next_idle_deadline(&self, state: &WmState, now: u64) -> Option<u64> {
        if self.buffers.is_empty() {
            return None;
        }

        next_expiry(&self.buffers, &self.retention, state, now)
    }

    fn destroyed(&mut self, buffer: &WlBuffer) {
        if self.buffers.contains_key(buffer) && !self.retention.destroyed.contains(buffer) {
            self.retention.destroyed.push(buffer.clone());
        }
    }

    fn reap_destroyed(&mut self, surfaces: &[Surface]) {
        self.retention.destroyed.retain(|buffer| {
            if attached(surfaces, buffer) {
                true
            } else {
                self.buffers.remove(buffer);
                self.retention.last_used.remove(buffer);
                false
            }
        });
    }
}

impl WmState {
    pub(crate) fn forget_dmabuf_import(&mut self, buffer: &WlBuffer) {
        if let Some(gpu) = &mut self.render.gpu {
            gpu.imports.destroyed(buffer);
            gpu.imports.reap_destroyed(&self.surfaces);
        }
    }

    pub(crate) fn reap_dmabuf_imports(&mut self) {
        if let Some(gpu) = &mut self.render.gpu {
            gpu.imports.reap_destroyed(&self.surfaces);
        }
    }
}
