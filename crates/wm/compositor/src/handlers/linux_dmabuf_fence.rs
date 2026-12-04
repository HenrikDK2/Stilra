use super::Image;
use crate::{
    effects::Region,
    state::{State, Surface},
};
use std::{
    collections::VecDeque,
    io,
    os::fd::{AsFd, OwnedFd},
};
use wayland_server::{
    Resource,
    protocol::{wl_buffer::WlBuffer, wl_callback::WlCallback},
};
use wm_sys::dmabuf::{Access, export_sync_file, sync_file_ready};
pub(crate) const TOKEN: u64 = u64::MAX - 1;

#[derive(Default)]
pub(crate) struct Pending {
    queue: VecDeque<Commit>,
    pub current: Option<WlBuffer>,
}
#[derive(Default)]
struct Color {
    description: Option<Option<wm_color::ColorDescription>>,
    pending: Option<crate::handlers::color_representation::PendingRepresentation>,
    cached: Option<crate::handlers::color_representation::SurfaceRepresentation>,
}
struct Commit {
    presentation:Vec<wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::WpPresentationFeedback>,
    color: Color,
    fence: Option<OwnedFd>,
    buffer: Option<Option<WlBuffer>>,
    damage: Vec<wm_core::layout::Rect>,
    callbacks: Vec<WlCallback>,
    opaque: Option<Region>,
    limits: wm_core::floating::Limits,
    layer: crate::state::layers::LayerLayout,
    serial: Option<u64>,
}
impl Commit {
    // Exchange just the state owned by this commit. Requests received while its
    // fence is pending stay on the surface for the next commit.
    fn swap(&mut self, surface: &mut Surface) {
        let feedback = if surface.sub.is_some() {
            &mut surface.presentation.cached
        } else {
            &mut surface.presentation.pending
        };
        std::mem::swap(feedback, &mut self.presentation);

        if surface.color.is_some() || self.color.description.is_some() {
            let color = surface.color.get_or_insert_with(Default::default);
            let slot = if surface.sub.is_some() {
                &mut color.cached
            } else {
                &mut color.pending
            };
            std::mem::swap(slot, &mut self.color.description);
        }
        if surface.representation.is_some()
            || self.color.pending.is_some()
            || self.color.cached.is_some()
        {
            let repr = surface.representation.get_or_insert_with(Default::default);
            if surface.sub.is_some() {
                std::mem::swap(&mut repr.cached, &mut self.color.cached)
            } else {
                std::mem::swap(&mut repr.pending, &mut self.color.pending)
            }
        }
        std::mem::swap(&mut self.buffer, &mut surface.pending);
        let damage = std::mem::take(&mut self.damage);
        self.damage.extend(surface.damage.iter());
        surface.damage.clear();
        for rect in damage {
            surface.damage.add(rect)
        }
        std::mem::swap(&mut self.opaque, &mut surface.pending_opaque);
        std::mem::swap(&mut self.limits, &mut surface.pending_limits);
        std::mem::swap(&mut self.layer, &mut surface.pending_layer);
        std::mem::swap(&mut self.serial, &mut surface.xpending);
    }
}
impl State {
    pub(crate) fn defer_dma(&mut self, index: usize, callbacks: Option<usize>) -> bool {
        let surface = &mut self.surfaces[index];
        let image = surface
            .pending
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(|buffer| buffer.data::<Image>());
        let acquire = || -> io::Result<Option<OwnedFd>> {
            let Some(image) = image.filter(|image| image.map.is_some()) else {
                return Ok(None);
            };
            let fd = export_sync_file(image.fd.as_fd(), Access::Read)?;
            if sync_file_ready(fd.as_fd())? {
                return Ok(None);
            }
            self.dma_poll.watch(fd.as_fd(), TOKEN)?;
            Ok(Some(fd))
        };
        let fence = match acquire() {
            Ok(fence) => fence,
            Err(_) => {
                surface
                    .obj
                    .post_error(0u32, "cannot acquire dma-buf write fence");
                return true;
            }
        };
        if fence.is_none() && surface.dma.queue.is_empty() {
            return false;
        }
        if surface.dma.queue.len() >= 64 {
            surface.obj.post_error(0u32, "too many deferred commits");
            return true;
        }

        let mut commit = Commit {
            presentation: Vec::new(),
            color: Color::default(),
            fence,
            buffer: None,
            damage: Vec::new(),
            opaque: None,
            limits: surface.pending_limits,
            layer: surface.pending_layer,
            serial: None,
            callbacks: surface
                .callbacks
                .drain(surface.committed_callbacks..callbacks.unwrap_or(surface.callbacks.len()))
                .collect(),
        };
        commit.swap(surface);
        surface.dma.queue.push_back(commit);
        true
    }
    pub(crate) fn ready_dma(&mut self) {
        for index in 0..self.surfaces.len() {
            let surface = &mut self.surfaces[index];
            // A later fence may wake epoll before the head of the queue. Drop
            // every signaled fd now, then apply only the ready prefix in order.
            for commit in &mut surface.dma.queue {
                if let Some(fd) = &commit.fence {
                    match sync_file_ready(fd.as_fd()) {
                        Ok(true) => commit.fence = None,
                        Ok(false) => {}
                        Err(_) => {
                            surface.obj.post_error(0u32, "invalid dma-buf fence");
                            return;
                        }
                    }
                }
            }
            loop {
                let surface = &mut self.surfaces[index];
                if surface
                    .dma
                    .queue
                    .front()
                    .is_none_or(|commit| commit.fence.is_some())
                {
                    break;
                }
                let mut commit = surface.dma.queue.pop_front().unwrap();
                commit.swap(surface);
                let mut pending_callbacks =
                    surface.callbacks.split_off(surface.committed_callbacks);
                surface.callbacks.append(&mut commit.callbacks);
                self.apply_commit(index);
                let surface = &mut self.surfaces[index];
                surface.callbacks.append(&mut pending_callbacks);
                commit.swap(surface);
            }
        }
    }
}

impl Pending {
    pub(super) fn holds(&self, buffer: &WlBuffer) -> bool {
        self.current.as_ref() == Some(buffer)
            || self
                .queue
                .iter()
                .any(|commit| commit.buffer.as_ref().and_then(Option::as_ref) == Some(buffer))
    }
    pub(crate) fn retire(
        &mut self,
        releases: &mut super::Release,
        id: u32,
        trace: &mut crate::trace::Trace,
    ) {
        releases.retire(self.current.take());
        for mut commit in self.queue.drain(..) {
            crate::handlers::presentation::discard(&mut commit.presentation, id, trace);
            releases.retire(commit.buffer.take().flatten())
        }
    }
}
