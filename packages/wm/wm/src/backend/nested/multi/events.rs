use super::*;
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel};

impl State {
    fn host_head_mut(&mut self, token: u64) -> Option<&mut HeadEvents> {
        self.host.multi.iter_mut().find(|head| head.token == token)
    }

    pub(in crate::backend::nested) fn host_point(&self, x: f64, y: f64) -> (f64, f64) {
        if let Some(output) = self
            .host
            .pointer_head
            .and_then(|token| self.host.multi.iter().find(|head| head.token == token))
            .and_then(|head| self.output_by_id(head.id))
        {
            return (
                x + f64::from(output.canvas.x),
                y + f64::from(output.canvas.y),
            );
        }

        let scale = self.host.output_scale().factor();

        (x * scale, y * scale)
    }

    pub(super) fn apply_nested_head_sizes(&mut self) {
        let mut changed = false;

        for head in self.host.multi.iter_mut().filter(|head| head.configured) {
            if let Some((w, h)) = head.size.take()
                && let Some(output) = self.outputs.iter_mut().find(|output| output.id == head.id)
                && (output.canvas.w, output.canvas.h) != (w, h)
            {
                output.canvas.w = w;
                output.canvas.h = h;
                changed = true;
            }
        }

        if changed {
            self.nested_outputs_resized();
        }
    }

    pub(super) fn head_pending(&self, output: u32) -> bool {
        self.surfaces.iter().any(|surface| {
            surface.callback_head == 0
                && (surface.committed_callbacks > 0
                    || surface.timing.ready
                    || surface.ready_feedback())
                && surface.output == Some(output)
        })
    }

    pub(super) fn submit_head(&mut self, output: u32, token: u64) {
        for index in 0..self.surfaces.len() {
            if self.surfaces[index].callback_head != 0
                || self.surfaces[index].output != Some(output)
            {
                continue;
            }

            let surface = &mut self.surfaces[index];
            surface.submitted_callbacks = surface.committed_callbacks;
            surface.submit_feedback(false);
            surface.callback_head = token;
        }
    }

    pub(super) fn cancel_head(&mut self, token: u64) {
        for surface in self
            .surfaces
            .iter_mut()
            .filter(|surface| surface.callback_head == token)
        {
            surface.callback_head = 0;
            surface.submitted_callbacks = 0;
            surface.cancel_feedback(&mut self.trace);
        }
    }

    pub(super) fn complete_head(&mut self, token: u64) {
        let frame = Frame::software(&mut self.presentation_seq, None);
        let now = (frame.ns / 1_000_000) as u32;
        let output = self
            .host
            .multi
            .iter()
            .find(|head| head.token == token)
            .map(|head| head.id);

        for surface in self
            .surfaces
            .iter_mut()
            .filter(|surface| surface.callback_head == token)
        {
            surface.callback_head = 0;
            let count = std::mem::take(&mut surface.submitted_callbacks);
            frame.complete_on(surface, &self.wl_outputs, output, &mut self.trace);

            if output.is_some() && surface.rect.is_some() {
                surface.committed_callbacks -= count;

                for callback in surface.callbacks.drain(..count) {
                    callback.done(now);
                }
            }
        }
    }
}

events!(
    wl_surface::WlSurface,
    u64,
    |_state, _object, _event, _token, _queue| {}
);

events!(
    xdg_surface::XdgSurface,
    u64,
    |state, object, event, token, _queue| {
        if let xdg_surface::Event::Configure { serial } = event
            && let Some(head) = state.host_head_mut(*token)
        {
            object.ack_configure(serial);
            head.configured = true;
        }
    }
);

events!(
    xdg_toplevel::XdgToplevel,
    u64,
    |state, _object, event, token, _queue| {
        match event {
            xdg_toplevel::Event::Close if state.host_head_mut(*token).is_some() => {
                state.exit = true
            }
            xdg_toplevel::Event::Configure { width, height, .. } => {
                if let Some(head) = state.host_head_mut(*token) {
                    head.size = ((5..=8192).contains(&width) && (5..=8192).contains(&height))
                        .then_some((width, height));
                }
            }
            _ => {}
        }
    }
);

events!(
    wl_buffer::WlBuffer,
    (u64, u64, usize),
    |state, _object, _event, tag, _queue| {
        if let Some(head) = state.host_head_mut(tag.0)
            && head.generation == tag.1
        {
            head.busy[tag.2] = false;
        }
    }
);

events!(
    wl_callback::WlCallback,
    (u64, u64),
    |state, _object, _event, tag, _queue| {
        if let Some(head) = state.host_head_mut(tag.0) {
            head.paced = false;
            state.complete_head(tag.0);

            if tag.1 != 0 {
                state.trace.push(Event::Number("present", tag.1));
            }
        }
    }
);
