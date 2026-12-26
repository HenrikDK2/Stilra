//! Draws the lock surfaces: the content on the primary monitor, a wallpaper on all of them.

use super::{App, Result, Screen, Stage, View};
use crate::background::{Monitor, configured, shown};
use stilra_lock_screen::{feel::Sample, sign_in};
use stilra_time::LocalTime;

impl App {
    /// Draws what changed and returns how many monitors that were.
    pub(super) fn paint(
        &mut self,
        time: &LocalTime,
        focused: bool,
        motion: &Sample,
    ) -> Result<usize> {
        let content = self.content_to_draw();
        let view = View {
            identity: &self.identity,
            time,
            edit: &self.secret,
            focused,
            caps: self.caps,
            note: self.note.as_ref().map(super::Note::text),
            failed: self.feel.shaking() || self.note.as_ref().is_some_and(super::Note::failed),
            shake: motion.shake,
            pop: motion.pop,
            levels: motion.frame.levels,
        };

        let background = self.painting.background();
        let monitors: Vec<_> = self
            .screens
            .outputs()
            .iter()
            .map(|output| Monitor {
                id: output.id(),
                connector: output.name().to_owned(),
                description: output.description().to_owned(),
            })
            .collect();
        let mut unpublished = Vec::new();
        let painted =
            self.screens
                .paint_rows(motion.moving, |id, screen, size, scale, memory, rows| {
                    if content == Some(id) {
                        self.sign_in.shown(id);
                    }

                    screen.draw_rows(
                        (sign_in::Surface { size, scale }, rows),
                        memory,
                        &mut self.painting,
                        (content == Some(id)).then_some(&view),
                        |width, height| {
                            let monitor = monitors.iter().find(|monitor| monitor.id == id);
                            shown(self.compositor, monitor, (width, height), background)
                                .unwrap_or_else(|| {
                                    unpublished.push(id);
                                    configured(monitor, (width, height), background)
                                })
                        },
                    );
                })?;

        if self.stage != Stage::Locking
            && !unpublished.is_empty()
            && let Some(late) = &mut self.late
        {
            for id in unpublished {
                late.wait_for(self.compositor, id);
            }
            self.show_arrived();
        }

        Ok(painted)
    }

    /// Draws the monitors whose own wallpaper is known now.
    pub(super) fn show_arrived(&mut self) {
        let Some(late) = &mut self.late else {
            return;
        };

        for output in late.arrived(self.compositor) {
            self.screens.refresh(output, Screen::forget_backdrop);
        }
    }
}
