use super::*;
use crate::handlers::output::output_id;
use crate::state::output_bit;
use wl_output::WlOutput;

pub(super) struct Entry {
    handle: Handle,
    title: String,
    app_id: String,
    states: u8,
    outputs: Vec<WlOutput>,
    parent: Option<Key>,
    initial: bool,
}

impl Entry {
    pub(super) fn new(handle: Handle) -> Self {
        Self {
            handle,
            title: String::new(),
            app_id: String::new(),
            states: 0,
            outputs: Vec::new(),
            parent: None,
            initial: true,
        }
    }

    pub(super) fn wlr(&self) -> Option<&WlrHandle> {
        match &self.handle {
            Handle::Wlr(handle) if handle.is_alive() => Some(handle),
            _ => None,
        }
    }

    pub(super) fn alive(&self) -> bool {
        match &self.handle {
            Handle::Ext(h) => h.is_alive(),
            Handle::Wlr(h) => h.is_alive(),
        }
    }

    pub(super) fn close(&self) {
        if self.alive() {
            match &self.handle {
                Handle::Ext(h) => h.closed(),
                Handle::Wlr(h) => h.closed(),
            }
        }
    }

    pub(super) fn update(
        &mut self,
        surface: &Surface,
        state: &State,
        parent: Option<(Key, Option<WlrHandle>)>,
    ) {
        if !self.alive() {
            return;
        }

        let mut changed = self.initial;

        let title = wm_core::text::clamp(&surface.window.title);

        if self.initial || self.title != title {
            title.clone_into(&mut self.title);

            match &self.handle {
                Handle::Ext(h) => h.title(self.title.clone()),
                Handle::Wlr(h) => h.title(self.title.clone()),
            }

            changed = true;
        }

        let app_id = wm_core::text::clamp(surface.window.app_id.as_deref().unwrap_or_default());

        if self.initial || self.app_id != app_id {
            app_id.clone_into(&mut self.app_id);

            match &self.handle {
                Handle::Ext(h) => h.app_id(self.app_id.clone()),
                Handle::Wlr(h) => h.app_id(self.app_id.clone()),
            }

            changed = true;
        }

        if let Handle::Wlr(handle) = &self.handle {
            use wlr_handle::State::{Activated, Fullscreen, Maximized, Minimized};
            let full = state.model.fullscreen(surface.id);
            let flags = [
                (Activated, state.focused.as_ref() == Some(&surface.obj)),
                (Fullscreen, full && handle.version() >= 2),
                (Minimized, state.minimized(surface)),
                (
                    Maximized,
                    !full && !surface.window.prefer_size && state.model.tiled(surface.id),
                ),
            ];
            let mask = flags
                .iter()
                .filter(|(_, enabled)| *enabled)
                .fold(0, |mask, (flag, _)| mask | (1 << *flag as u32));
            if self.initial || self.states != mask {
                handle.state(
                    flags
                        .into_iter()
                        .filter(|(_, enabled)| *enabled)
                        .flat_map(|(flag, _)| (flag as u32).to_ne_bytes())
                        .collect(),
                );
                self.states = mask;
                changed = true;
            }

            changed |= sync_outputs(
                handle,
                &mut self.outputs,
                surface.entered,
                &state.displays.wl,
            );

            let parent_key = parent.as_ref().map(|(key, _)| *key);

            if handle.version() >= 3 && (self.initial || self.parent != parent_key) {
                handle.parent(parent.as_ref().and_then(|(_, handle)| handle.as_ref()));
                self.parent = parent_key;
                changed = true;
            }
        }

        if changed {
            match &self.handle {
                Handle::Wlr(h) => h.done(),
                Handle::Ext(h) => h.done(),
            }
        }

        self.initial = false;
    }
}

fn sync_outputs(
    handle: &WlrHandle,
    outputs: &mut Vec<WlOutput>,
    entered: u32,
    available: &[WlOutput],
) -> bool {
    let mut changed = false;
    outputs.retain(|output| {
        if !output.is_alive() {
            return false;
        }

        // The window left this output (or is hidden).
        if entered & output_bit(output_id(output)) == 0 {
            handle.output_leave(output);
            changed = true;
            return false;
        }

        true
    });

    // Hidden windows still leave previous outputs, but cannot enter new ones.
    if entered != 0 {
        let client = handle.id();
        for output in available {
            if output.id().same_client_as(&client)
                && output.is_alive()
                && entered & output_bit(output_id(output)) != 0
                // perf-ok: small bounded `outputs`; linear scan beats building an index
                && !outputs.contains(output)
            {
                handle.output_enter(output);
                outputs.push(output.clone());
                changed = true;
            }
        }
    }

    changed
}
