use super::Desktop;

impl Desktop {
    /// Whether any window on any workspace (including minimized) is fullscreen.
    pub fn has_fullscreen(&self) -> bool {
        self.fullscreen_count > 0
    }

    pub fn fullscreen(&self, id: u32) -> bool {
        self.has_fullscreen()
            && self
                .windows_with_minimized()
                .any(|w| w.id == id && w.fullscreen)
    }

    /// The only fullscreen window across all workspaces, including minimized windows.
    pub fn sole_fullscreen(&self) -> Option<u32> {
        if self.fullscreen_count != 1 {
            return None;
        }

        self.windows_with_minimized()
            .find(|w| w.fullscreen)
            .map(|w| w.id)
    }

    fn windows_with_minimized(&self) -> impl Iterator<Item = &super::Window> {
        self.spaces.iter().flat_map(|space| {
            space
                .windows
                .iter()
                .chain(space.minimized.iter().map(|(_, window)| window))
        })
    }

    pub fn set_fullscreen(&mut self, id: u32, on: bool) {
        if let Some(window) = self
            .spaces
            .iter_mut()
            .flat_map(|space| {
                space
                    .windows
                    .iter_mut()
                    .chain(space.minimized.iter_mut().map(|(_, window)| window))
            })
            .find(|w| w.id == id)
        {
            let was = std::mem::replace(&mut window.fullscreen, on);

            if on && !was {
                self.fullscreen_count += 1;
            } else if !on && was {
                self.fullscreen_count -= 1;
            }
        }
    }

    /// Toggles fullscreen on the focused window.
    pub fn toggle(&mut self) {
        let space = &mut self.spaces[self.active()];

        if let Some(window) = space.windows.get_mut(space.index) {
            window.fullscreen = !window.fullscreen;

            if window.fullscreen {
                self.fullscreen_count += 1;
            } else {
                self.fullscreen_count -= 1;
            }
        }
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::keymap::Mods;

    fn desktop() -> Desktop {
        let config = Config::parse("", Mods::SUPER).unwrap();
        Desktop::new(config.layouts, 1920, 1080)
    }

    #[test]
    fn sole_fullscreen_counts_minimized_and_multiple_windows() {
        let mut model = desktop();
        model.insert_with_geometry(1, None, None);
        model.insert_with_geometry(2, None, None);
        assert_eq!(model.sole_fullscreen(), None);

        model.set_fullscreen(1, true);
        assert_eq!(model.sole_fullscreen(), Some(1));
        model.set_fullscreen(2, true);
        assert_eq!(model.sole_fullscreen(), None);
        model.set_fullscreen(2, false);
        assert!(model.set_minimized(1, true));
        assert_eq!(model.sole_fullscreen(), Some(1));
    }

    #[test]
    fn fullscreen_count_tracks_all_transitions() {
        let mut model = desktop();
        assert!(!model.has_fullscreen());
        assert!(!model.fullscreen(1));

        model.insert_with_geometry(1, None, None);
        model.insert_with_geometry(2, None, None);
        assert!(!model.has_fullscreen());

        // Idempotent enable counts once.
        model.set_fullscreen(1, true);
        model.set_fullscreen(1, true);
        assert!(model.has_fullscreen());
        assert!(model.fullscreen(1));
        assert!(!model.fullscreen(2));

        // Minimize preserves fullscreen state; unminimize preserves it too.
        assert!(model.set_minimized(1, true));
        assert!(model.has_fullscreen());
        assert!(model.fullscreen(1));
        assert!(model.set_minimized(1, false));
        assert!(model.has_fullscreen());

        // Sending across workspaces preserves count.
        model.focus(1);
        model.send(1);
        assert!(model.has_fullscreen());
        assert!(model.fullscreen(1));

        // Disabling clears count.
        model.set_fullscreen(1, false);
        assert!(!model.has_fullscreen());
        assert!(!model.fullscreen(1));

        // Toggle on/off on focused window 2.
        model.focus(2);
        model.toggle();
        assert!(model.has_fullscreen());
        assert!(model.fullscreen(2));
        model.toggle();
        assert!(!model.has_fullscreen());

        // Removing a visible fullscreen window decrements count.
        model.toggle();
        assert!(model.has_fullscreen());
        model.remove(2);
        assert!(!model.has_fullscreen());

        // Removing a minimized fullscreen window decrements count.
        model.set_fullscreen(1, true);
        assert!(model.set_minimized(1, true));
        assert!(model.has_fullscreen());
        model.remove(1);
        assert!(!model.has_fullscreen());
    }
}
