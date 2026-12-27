//! Which lock output shows the content: the primary one of the compositor.

use super::LockViews;
use crate::wl::wayland_client::{Connection, Dispatch, QueueHandle};
use crate::wl::{Globals, Output, OutputId, panel_protocol::monitors::wm_monitors_v1::*};

/// Receives the name of the primary output; `lock_views!` implements it.
pub trait PrimaryHandler {
    fn primary_changed(&mut self, name: String);
}

/// Dispatches the compositor's outputs protocol for `lock_views!`.
pub struct LockViewsOutputs;

impl<D: Dispatch<WmMonitorsV1, ()> + PrimaryHandler> Dispatch<WmMonitorsV1, (), D>
    for LockViewsOutputs
{
    fn event(
        state: &mut D,
        _: &WmMonitorsV1,
        event: Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        if let Event::Primary { name } = event {
            state.primary_changed(name);
        }
    }
}

pub(super) enum Primary {
    /// This compositor does not tell.
    Untold,
    /// Its name, once the compositor sent it.
    Named(Option<String>),
}

impl Primary {
    pub(super) fn ask<D: Dispatch<WmMonitorsV1, ()> + 'static>(
        globals: &Globals,
        queue: &QueueHandle<D>,
    ) -> Self {
        match globals.try_bind::<WmMonitorsV1, D>(queue, 1) {
            Some(_) => Self::Named(None),
            None => Self::Untold,
        }
    }
}

impl<D, V> LockViews<D, V> {
    /// The output that shows the content. `None` until the compositor said which one is the
    /// primary output and that one has a size.
    pub fn content(&self) -> Option<OutputId> {
        self.content
    }

    pub fn set_primary(&mut self, name: String) {
        self.primary = Primary::Named(Some(name));
        self.settle_content();
    }

    /// Moves the content to the primary output. It stays where it is while that one has no
    /// surface of a known size yet, so that it is never on two outputs nor on a wrong one.
    pub(super) fn settle_content(&mut self) {
        let ready = |id: &OutputId| {
            let screen = self.screens.get(id);
            screen.is_some_and(|screen| !screen.size.is_empty())
        };
        let current = self.content.filter(ready);
        let next = match &self.primary {
            Primary::Untold => current.or_else(|| self.screens.keys().copied().find(ready)),
            Primary::Named(name) => {
                let mut outputs = self.outputs.iter();
                let primary = outputs.find(|output| Some(output.name()) == name.as_deref());
                primary.map(Output::id).filter(ready).or(current)
            }
        };

        if next == self.content {
            return;
        }

        for id in [self.content, next].into_iter().flatten() {
            if let Some(screen) = self.screens.get_mut(&id) {
                screen.invalidate();
            }
        }

        self.content = next;
    }
}
