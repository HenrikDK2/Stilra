//! Dead protocol buffers may still carry a current, pending or queued image.
use super::{Imports, Surface, WlBuffer};
use crate::state::State as WmState;
use std::collections::HashMap;
use wayland_server::Resource;
use wm_buffer::dmabuf::yuv::conversion::Key;

/// Compose frames an unheld live imported GPU texture may stay cached while idle.
const IDLE_FRAMES: u64 = 64;
/// Maximum unheld live GPU texture imports retained across compose frames.
const MAX_UNHELD_IMPORTS: usize = 16;
/// Separate cap for failed-import (`None`) sentinels so they cannot evict GPU textures.
const MAX_UNHELD_FAILED: usize = 64;

#[derive(Default)]
pub(super) struct State {
    /// Destroyed protocol buffers still used by a current or deferred attachment.
    pub(super) destroyed: Vec<WlBuffer>,
    /// Monotonic compose-frame counter incremented once per `purge`.
    tick: u64,
    /// Last compose tick each cached buffer was imported, reused, or held by a surface.
    last_used: HashMap<WlBuffer, u64>,
}

#[cfg(feature = "unit-tests")]
mod tests;

fn held(surfaces: &[Surface], buffer: &WlBuffer) -> bool {
    surfaces.iter().any(|surface| {
        surface.staged.buffer.as_set() == Some(buffer)
            || surface.dma.holds(buffer)
            || surface.sub.as_ref().is_some_and(|sub| sub.caches(buffer))
    })
}

fn evict_excess<T>(
    buffers: &mut HashMap<WlBuffer, (Option<T>, Option<Key>)>,
    retention: &State,
    surfaces: &[Surface],
    imported: bool,
    cap: usize,
) {
    let count = buffers
        .iter()
        .filter(|(buffer, (texture, _))| texture.is_some() == imported && !held(surfaces, buffer))
        .count();
    if count <= cap {
        return;
    }

    let mut unheld: Vec<(u64, WlBuffer)> = buffers
        .iter()
        .filter(|(buffer, (texture, _))| texture.is_some() == imported && !held(surfaces, buffer))
        .map(|(buffer, _)| {
            let last = retention.last_used.get(buffer).copied().unwrap_or(0);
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
    surfaces: &[Surface],
) {
    retention.tick = retention.tick.saturating_add(1);
    let tick = retention.tick;

    buffers.retain(|buffer, (texture, _)| {
        if held(surfaces, buffer) {
            retention.last_used.insert(buffer.clone(), tick);
            return true;
        }

        if !buffer.is_alive() {
            return false;
        }

        let last = *retention
            .last_used
            .entry(buffer.clone())
            .or_insert_with(|| tick.saturating_sub(1));
        !(texture.is_some() && tick.saturating_sub(last) >= IDLE_FRAMES)
    });

    evict_excess(buffers, retention, surfaces, true, MAX_UNHELD_IMPORTS);
    evict_excess(buffers, retention, surfaces, false, MAX_UNHELD_FAILED);

    retention
        .last_used
        .retain(|buffer, _| buffers.contains_key(buffer));
    retention
        .destroyed
        .retain(|buffer| buffers.contains_key(buffer));
}

impl Imports {
    pub(super) fn touch(&mut self, buffer: &WlBuffer) {
        self.retention
            .last_used
            .insert(buffer.clone(), self.retention.tick);
    }

    pub(super) fn note_import(&mut self, buffer: &WlBuffer) {
        self.touch(buffer);
        if !buffer.is_alive() {
            self.destroyed(buffer);
        }
    }

    /// Keep active client swapchain imports while bounding idle and unheld VRAM retention.
    /// Submitted frames own a separate reference until device-confirmed completion.
    pub(in crate::render::gpu) fn purge(&mut self, surfaces: &[Surface]) {
        purge_map(&mut self.buffers, &mut self.retention, surfaces);
    }

    pub(super) fn destroyed(&mut self, buffer: &WlBuffer) {
        if self.buffers.contains_key(buffer) && !self.retention.destroyed.contains(buffer) {
            self.retention.destroyed.push(buffer.clone());
        }
    }

    /// Event cleanup visits only dead imports that could not be freed at destruction.
    fn reap_destroyed(&mut self, surfaces: &[Surface]) {
        self.retention.destroyed.retain(|buffer| {
            if held(surfaces, buffer) {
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
