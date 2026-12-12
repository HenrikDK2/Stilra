use super::{Desktop, Result, Scene};

fn position(scene: &Scene) -> Option<[i64; 2]> {
    let [x, y, w, h] = scene.windows.get(&scene.focus)?.rect;
    Some([2 * x + w, 2 * y + h])
}

impl Desktop<'_> {
    fn navigate(&mut self, direction: &str, axis: usize, sign: i64, swap: bool) -> Result<()> {
        let before = self.snapshot()?;
        let origin = position(&before).ok_or("no focused window")?;
        let key = format!("Super+{}{direction}", if swap { "Shift+" } else { "" });
        self.check(&key, if swap { "tile moved" } else { "focus moved" }, |s| {
            (s.focus == before.focus) == swap
                && position(s).is_some_and(|p| sign * (p[axis] - origin[axis]) > 0)
        })?;
        Ok(())
    }

    pub(super) fn windows(&mut self, terminal: &str) -> Result<()> {
        self.open("Super+Return", terminal)?;
        self.open("Super+E", "files")?;
        self.open("Ctrl+Alt+Delete", "stilra-task-manager")?;

        let first = self.snapshot()?;
        if first.windows.len() != 3
            || ![terminal, "files", "stilra-task-manager"]
                .iter()
                .all(|role| {
                    first
                        .visible
                        .get(role)
                        .is_some_and(|(id, _)| first.windows.contains_key(id))
                })
        {
            return Err(format!("expected the three launched tiles, got {first:?}"));
        }
        let moved = first.focus;
        self.check("Alt+Tab", "focus advanced", |s| {
            s.focus != 0 && s.focus != moved
        })?;
        self.check("Super+Tab", "retiled", |s| s.windows != first.windows)?;
        self.check("Super+Shift+Tab", "restored layout", |s| {
            s.windows == first.windows
        })?;
        // Master-stack with three windows. Start at the lower right, then traverse
        // each axis in both directions, first moving focus then moving the tile.
        self.send("Super+Right")?;
        self.send("Super+Down")?;
        for swap in [false, true] {
            for (direction, axis, sign) in [
                ("Up", 1, -1),
                ("Down", 1, 1),
                ("Left", 0, -1),
                ("Right", 0, 1),
            ] {
                self.navigate(direction, axis, sign, swap)?;
            }
            self.send("Super+Down")?;
        }
        let window = self.snapshot()?.focus;
        for (key, on, what) in [
            ("Super+T", true, "floating"),
            ("Super+T", false, "tiled"),
            ("Super+F", true, "fullscreen"),
            ("Super+F", false, "restored"),
        ] {
            self.check(key, what, |s| {
                s.focus == window
                    && s.windows.get(&window).is_some_and(|w| {
                        (if key == "Super+T" {
                            w.floating
                        } else {
                            w.fullscreen
                        }) == on
                    })
            })?;
        }
        for workspace in (2..=10).chain([1]) {
            let digit = workspace % 10;
            self.check(
                &format!("Super+Shift+{digit}"),
                &format!("window {window} sent to {workspace}"),
                |s| {
                    s.workspace != workspace
                        && s.windows
                            .get(&window)
                            .is_some_and(|w| w.workspace == workspace)
                },
            )?;
            if workspace == 2 {
                self.check("Super+W", "overview selected workspace 2", |s| {
                    s.workspace == 2 && s.focus == window
                })?;
                self.send("Super+1")?;
                self.wait("return from overview", |s| s.workspace == 1)?;
            }
            self.check(
                &format!("Super+{digit}"),
                &format!("workspace {workspace}, focus {window}"),
                |s| s.workspace == workspace && s.focus == window,
            )?;
        }
        for key in ["Super+D", "Alt+F4"] {
            let id = self.snapshot()?.focus;
            if id == 0 {
                return Err(format!("{key}: no focused window"));
            }
            self.check(key, &format!("closed window {id}"), |s| {
                !s.windows.contains_key(&id)
            })?;
        }
        Ok(())
    }
}
