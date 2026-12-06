//! Floating stack: workspace floating mode, floating and tiling windows,
//! and floating placement.

use super::Desktop;
use crate::floating::bounded;
use crate::layout::Rect;

impl Desktop {
    pub fn floating_mode(&self, workspace: usize) -> bool {
        self.spaces[workspace].floating_mode
    }

    /// Switches a workspace between floating and tiling every window.
    pub fn set_workspace_mode(&mut self, workspace: usize, floating: bool) {
        let space = &mut self.spaces[workspace];

        if space.floating_mode == floating {
            return;
        }

        space.floating_mode = floating;

        for (i, window) in space.windows.iter_mut().enumerate() {
            if window.floating == floating {
                continue;
            }

            if floating {
                window.slot = i;
                window.rect = window.saved.unwrap_or(window.rect);
            } else {
                window.saved = Some(window.rect);
            }

            window.floating = floating;
            window.placed_by_drop = false;
        }

        self.retile(workspace);
    }

    /// Floating windows on shown workspaces, bottom to top; the focused
    /// monitor's come last.
    pub fn stack(&self) -> impl Iterator<Item = u32> + '_ {
        let focused = self.focused;
        let others = self
            .monitors
            .iter()
            .enumerate()
            .filter(move |&(i, _)| i != focused)
            .map(|(_, monitor)| monitor);

        others
            .chain(std::iter::once(&self.monitors[focused]))
            .flat_map(|monitor| {
                let space = &self.spaces[monitor.workspace];
                space.windows[space.tiled()..].iter().map(|w| w.id)
            })
    }

    pub fn floating(&self, id: u32) -> bool {
        self.stack().any(|w| w == id)
    }

    /// Starts a move of a manually placed tile from its current layout rectangle.
    pub fn placed_tile(&self, id: u32) -> Option<Rect> {
        let workspace = self.workspace_on(self.window_monitor(id)?)?;
        self.spaces[workspace]
            .windows
            .iter()
            .find(|window| window.id == id && window.placed_by_drop && !window.fullscreen)
            .map(|window| window.rect)
    }

    /// Floats or tiles a window on the active workspace and focuses it.
    /// Returns false when the window is missing or already in that state.
    ///
    /// A newly floating window uses its last floating rectangle, else
    /// `initial`; a newly tiled window returns to its previous slot.
    pub fn set_float(&mut self, id: u32, floating: bool, initial: Rect) -> bool {
        let space = &mut self.spaces[self.active()];
        let Some(i) = space
            .windows
            .iter()
            .position(|w| w.id == id && w.floating != floating)
        else {
            return false;
        };

        let mut window = space.windows.remove(i);
        window.floating = floating;
        window.placed_by_drop = false;

        if floating {
            window.slot = i;
            window.rect = window.saved.unwrap_or(initial);
            space.index = space.windows.len();
        } else {
            window.saved = Some(window.rect);
            space.index = window.slot.min(space.tiled());
        }

        space.windows.insert(space.index, window);
        self.retile(self.active());

        true
    }

    /// Moves a floating window on the active workspace, kept reachable.
    pub fn place(&mut self, id: u32, rect: Rect) {
        let space = &mut self.spaces[self.active()];
        let area = space.area;
        let Some(window) = space.windows.iter_mut().find(|w| w.id == id && w.floating) else {
            return;
        };

        window.rect = bounded(rect, area);
    }
}
