use super::{Clock, advance::mix_color, path::mix_rect};
use crate::state::State;
use wm_core::layout::Rect;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Highlight {
    pub rect: Rect,
    pub color: [u8; 4],
}

struct Transition {
    from: Highlight,
    to: Highlight,
    clock: Clock,
}

#[derive(Default)]
pub(super) struct Preview {
    target: Option<Rect>,
    transition: Option<Transition>,
    pub(super) drawn: Option<Highlight>,
}

impl Preview {
    pub(super) fn active(&self) -> bool {
        self.transition.is_some()
    }
}

impl State {
    pub(crate) fn tile_highlight(&self) -> Option<Highlight> {
        if self.session_lock.locked() {
            return None;
        }

        self.anim.preview.drawn
    }

    pub(crate) fn show_tile_preview(&mut self, target: Option<Rect>) {
        let preview = &mut self.anim.preview;

        if preview.target == target {
            return;
        }

        preview.target = target;
        let accent = self.outline.active;

        let (rect, color) = match target {
            Some(rect) => (rect, accent),
            None => {
                let Some(drawn) = preview.drawn else {
                    preview.transition = None;
                    return;
                };

                (drawn.rect, [accent[0], accent[1], accent[2], 0])
            }
        };

        let from = preview.drawn.unwrap_or(Highlight {
            rect,
            color: [color[0], color[1], color[2], 0],
        });
        let to = Highlight { rect, color };
        let now = stilra_sys::time::monotonic_ns();

        let motion = if from.rect == to.rect {
            self.anim.settings.focus
        } else {
            self.anim.settings.retile
        };
        self.anim.preview.transition =
            self.anim
                .clock(motion, now)
                .map(|clock| Transition { from, to, clock });

        if self.anim.preview.active() {
            self.advance_tile_preview(now);
        } else {
            self.draw_tile_preview(target.map(|_| to));
        }
    }

    pub(super) fn advance_tile_preview(&mut self, now: u64) {
        let Some(transition) = &self.anim.preview.transition else {
            return;
        };

        let (progress, done) = transition.clock.progress(now);
        let color = mix_color(transition.from.color, transition.to.color, progress);
        let next = (color[3] != 0).then(|| Highlight {
            rect: mix_rect(transition.from.rect, transition.to.rect, progress),
            color,
        });

        if done {
            self.anim.preview.transition = None;
        }

        self.draw_tile_preview(next);
    }

    fn draw_tile_preview(&mut self, next: Option<Highlight>) {
        let before = self.anim.preview.drawn;

        if before == next {
            return;
        }

        if before.is_none() && next.is_some() {
            self.restore_frame_image();
        }

        for highlight in [before, next].into_iter().flatten() {
            self.dirty.add(highlight.rect);
        }

        self.anim.preview.drawn = next;
    }
}
