//! Floating stack: workspace floating mode, floating and tiling windows,
//! and floating placement.

use super::Desktop;
use crate::floating::{bounded, keep_corner};
use crate::layout::Rect;

impl Desktop {
    pub fn floating_mode(&self, workspace: usize) -> bool {
        self.spaces[workspace].floating_mode
    }

    /// Resolve explicit placement before falling back to size and role hints.
    /// The caller supplies the window's workspace, which may be hidden.
    pub fn float_preference(
        &self,
        workspace: usize,
        rule: Option<bool>,
        client: Option<bool>,
    ) -> Option<bool> {
        rule.or_else(|| self.floating_mode(workspace).then_some(true))
            .or(client)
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

    /// Floating placement, including minimized windows and hidden workspaces.
    pub fn floating_anywhere(&self, id: u32) -> bool {
        self.spaces.iter().any(|space| {
            space.windows[space.tiled()..].iter().any(|w| w.id == id)
                || space
                    .minimized
                    .iter()
                    .any(|(_, w)| w.id == id && w.floating)
        })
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

    /// Floats or tiles a window on a shown workspace and focuses it there.
    /// Returns false when the window is not shown or already in that state.
    ///
    /// A newly floating window uses its last floating rectangle, else
    /// `initial`; a newly tiled window returns to its previous slot.
    pub fn set_float(&mut self, id: u32, floating: bool, initial: Rect) -> bool {
        let Some(workspace) = self
            .window_monitor(id)
            .and_then(|monitor| self.workspace_on(monitor))
        else {
            return false;
        };
        let space = &mut self.spaces[workspace];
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
        self.retile(workspace);

        true
    }

    /// A client gained a floating hint after map. Keep the workspace, focus
    /// and minimization state intact, even for silent background launches.
    pub fn float_from_hint(&mut self, id: u32, rect: Rect) -> bool {
        let Some(workspace) = self.workspace_of(id) else {
            return false;
        };
        let space = &mut self.spaces[workspace];
        let rect = bounded(rect, space.area);
        if let Some((slot, window)) = space.minimized.iter_mut().find(|(_, w)| w.id == id) {
            if window.floating || window.placed_by_drop || window.reservation.is_some() {
                return false;
            }
            window.floating = true;
            window.slot = *slot;
            window.rect = rect;
            return true;
        }

        let Some(index) = space.windows.iter().position(|w| {
            w.id == id && !w.floating && !w.placed_by_drop && w.reservation.is_none()
        }) else {
            return false;
        };
        let mut window = space.windows.remove(index);
        window.floating = true;
        window.slot = index;
        window.rect = rect;

        // Only a focused window should rise above existing floats.
        if index == space.index {
            space.index = space.windows.len();
            space.windows.push(window);
        } else {
            let slot = space.tiled();
            if index < space.index && space.index <= slot {
                space.index -= 1;
            }
            space.windows.insert(slot, window);
        }
        self.retile(workspace);
        true
    }

    /// Keep a floating client's center when it chooses a new size, including
    /// on a background workspace or while temporarily minimized.
    pub fn resize_from_hint(&mut self, id: u32, size: (i32, i32), border: i32) -> bool {
        let Some(workspace) = self.workspace_of(id) else {
            return false;
        };
        let space = &mut self.spaces[workspace];
        let Some(window) = space
            .windows
            .iter_mut()
            .chain(space.minimized.iter_mut().map(|(_, w)| w))
            .find(|w| w.id == id && w.floating)
        else {
            return false;
        };
        let r = window.rect;
        let rect = crate::floating::Limits::default().centered(
            (r.x + r.w / 2, r.y + r.h / 2),
            size,
            border,
        );
        window.rect = bounded(keep_corner(rect, r, space.area), space.area);
        window.rect != r
    }

    /// Gives a floating window a size its client chose, centered at `rect`.
    pub fn recenter(&mut self, id: u32, rect: Rect) {
        let (Some(workspace), Some(from)) = (self.workspace_of(id), self.rect(id)) else {
            return;
        };
        self.place(id, keep_corner(rect, from, self.spaces[workspace].area));
    }

    /// Moves a floating window that the pointer on `monitor` holds. It may leave its own
    /// monitor for another one, and stays reachable on one of them.
    pub fn carry(&mut self, id: u32, rect: Rect, monitor: usize) {
        let reachable = self
            .monitors
            .iter()
            .any(|shown| bounded(rect, shown.area) == rect);
        let rect = if reachable {
            rect
        } else {
            bounded(rect, self.monitor_area(monitor))
        };

        if let Some(window) = self.floating_window(id) {
            window.rect = rect;
        }
    }

    /// Moves a floating window, kept reachable on its own workspace.
    pub fn place(&mut self, id: u32, rect: Rect) {
        let Some(workspace) = self.workspace_of(id) else {
            return;
        };
        let area = self.spaces[workspace].area;

        if let Some(window) = self.floating_window(id) {
            window.rect = bounded(rect, area);
        }
    }

    fn floating_window(&mut self, id: u32) -> Option<&mut super::Window> {
        self.spaces
            .iter_mut()
            .flat_map(|space| &mut space.windows)
            .find(|window| window.id == id && window.floating)
    }
}

impl wm_core_api::workspace::FloatingStack for Desktop {
    #[inline]
    fn stack(&self) -> impl Iterator<Item = u32> + '_ {
        Desktop::stack(self)
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
mod tests {
    use super::super::ownership::tests::connect;
    use super::*;
    use crate::{
        config::{App, Config},
        keymap::Mods,
    };

    #[test]
    fn late_hints_preserve_activation_workspace_and_saved_geometry() {
        let config = Config::parse("", Mods::SUPER).unwrap();
        let mut model = Desktop::new(config.layouts, 1920, 1080);
        let rect = Rect::new(400, 300, 240, 180);
        for id in 1..=3 {
            model.insert_with_geometry(id, None, None);
        }
        model.focus(2);
        for id in [1, 3, 2] {
            assert!(model.float_from_hint(id, rect));
            assert_eq!(model.current(), Some(2));
            assert_eq!(model.rect(id), Some(rect));
        }
        model.set_minimized(2, true);
        model.switch(1);
        assert!(model.resize_from_hint(2, (196, 256), 2));
        assert_eq!(model.active_workspace(), 1);
        assert!(model.minimized(2));
        model.switch(0);
        model.set_minimized(2, false);
        assert_eq!(model.rect(2), Some(Rect::new(420, 260, 200, 260)));
    }

    #[test]
    fn a_window_beside_the_focused_monitor_floats_and_tiles_where_it_is() {
        let config = Config::parse("", Mods::SUPER).unwrap();
        let mut model = Desktop::new(config.layouts, 1920, 1080);
        let left = Rect::new(0, 0, 1920, 1080);
        let right = Rect::new(1920, 0, 1280, 720);
        connect(&mut model, &[left, right]);
        model.focus_monitor(1);
        model.insert_with_geometry(7, None, None);
        let tile = model.rect(7).unwrap();
        model.focus_monitor(0);

        let floating = Rect::new(2100, 100, 300, 200);
        assert!(model.set_float(7, true, floating));
        assert_eq!(model.rect(7), Some(floating));
        assert!(model.set_float(7, false, floating));
        assert_eq!(model.rect(7), Some(tile));
        assert_eq!(model.focused_monitor(), 0);

        // A window on a workspace no monitor shows stays as it is.
        model.focus_monitor(1);
        model.switch(5);
        assert!(!model.set_float(7, true, floating));
    }

    #[test]
    fn a_window_beside_the_focused_monitor_keeps_the_size_it_chose() {
        let config = Config::parse("", Mods::SUPER).unwrap();
        let mut model = Desktop::new(config.layouts, 1920, 1080);
        let right = Rect::new(1920, 0, 1280, 720);
        let left = Rect::new(0, 0, 1920, 1080);
        connect(&mut model, &[left, right]);
        model.focus_monitor(1);
        model.insert_with_geometry(7, None, Some(Rect::new(2100, 100, 300, 200)));
        model.focus_monitor(0);

        let chosen = Rect::new(2000, 80, 500, 400);
        model.place(7, chosen);
        assert_eq!(model.rect(7), Some(chosen));
        // Reachable on its own monitor, not on the focused one.
        model.place(7, Rect::new(0, 0, 500, 400));
        assert_eq!(model.rect(7), Some(Rect::new(1452, 0, 500, 400)));
    }

    #[test]
    fn hidden_window_uses_its_own_workspace_and_explicit_rule_before_unmaximize() {
        let config = Config::parse("", Mods::SUPER).unwrap();
        let mut model = Desktop::new(config.layouts, 1920, 1080);
        model.insert_with_geometry(1, None, None);
        model.switch(1);
        model.set_workspace_mode(1, true);
        let workspace = model.workspace_of(1).unwrap();
        assert_eq!(model.float_preference(workspace, None, None), None);
        assert_eq!(
            model.float_preference(workspace, Some(false), Some(true)),
            Some(false)
        );
        assert_eq!(model.float_preference(1, None, None), Some(true));
    }

    #[test]
    fn explicit_app_rules_and_reserved_tiles_beat_automatic_placement() {
        let config = Config::parse(
            "app *tool {\n floating = yes\n}\napp tiled-tool {\n floating = no\n}\napp editor {\n workspace = 2\n tile-slot = 1\n}\n", Mods::SUPER
        ).unwrap();
        assert_eq!(App::float_rule(&config.apps, "my-tool"), Some(true));
        assert_eq!(App::float_rule(&config.apps, "tiled-tool"), Some(false));
        assert_eq!(App::float_rule(&config.apps, "editor"), Some(false));
        assert_eq!(App::float_rule(&config.apps, "unrelated"), None);
    }
}
