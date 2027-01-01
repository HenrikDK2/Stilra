//! Finger-driven workspace slides reuse the normal animated window path.

use super::{Path, Track};
use crate::render::Damage;
use crate::state::State;
use crate::window_management::window::WindowSurface as _;
use wm_core::layout::Rect;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PreviewEnd {
    Commit,
    Restore,
    AnimateBack,
}

struct Tile {
    id: u32,
    base: Rect,
    entrance: i32,
}

#[derive(Default)]
pub(crate) struct Preview {
    tiles: Vec<Tile>,
    target: Option<usize>,
    offset: i32,
    clip: Option<Rect>,
    commit: Option<(i32, Rect)>,
}

impl Preview {
    pub fn active(&self) -> bool {
        self.clip.is_some()
    }

    pub fn shows(&self, id: u32) -> bool {
        self.clip.is_some() && self.tiles.iter().any(|tile| tile.id == id)
    }

    pub fn take_commit(&mut self) -> Option<(i32, Rect)> {
        self.commit.take()
    }
}

/// Animation workspace swipe behaviour of the compositor.
pub(crate) trait AnimationWorkspaceSwipeState {
    fn preview_workspace(&mut self, target: usize, delta: f64);
    fn end_workspace_preview(&mut self, end: PreviewEnd);
}

impl AnimationWorkspaceSwipeState for State {
    fn preview_workspace(&mut self, target: usize, delta: f64) {
        let monitor = self.model.focused_monitor();
        let elsewhere = self.model.opens_on(target) != monitor;

        if elsewhere || self.model.monitor_of_workspace(target).is_some() {
            self.end_workspace_preview(PreviewEnd::Restore);
            return;
        }

        let output = &self.outputs[monitor];
        let clip = output.canvas;
        let offset = (delta * output.scale.factor()).round() as i32;
        let offset = offset.clamp(-clip.w, clip.w);
        let current = self.model.active_workspace();
        let preview = &self.render.anim.swipe;

        if preview.target != Some(target) || preview.clip != Some(clip) {
            self.end_workspace_preview(PreviewEnd::Restore);
            let entrance = if target > current { clip.w } else { -clip.w };
            let preview = &mut self.render.anim.swipe;
            preview.clip = Some(clip);
            preview.target = Some(target);
            preview.offset = 0;

            for (workspace, incoming) in [(current, false), (target, true)] {
                let entrance = if incoming { entrance } else { 0 };

                for (id, rect) in self.model.workspace_windows(workspace) {
                    // perf-ok: once per gesture start, and the match also depends on `mapped`.
                    let Some(surface) = self.surfaces.iter().find(|s| s.id == id && s.mapped)
                    else {
                        continue;
                    };

                    let tile = if incoming {
                        surface
                            .rect
                            .is_none()
                            .then(|| surface.tile(rect, self.model.floating(id), true))
                    } else {
                        surface.rect
                    };

                    if let Some(base) = tile {
                        preview.tiles.push(Tile { id, base, entrance });
                    }
                }
            }

            self.render
                .anim
                .tracks
                // perf-ok: small bounded `tiles`; linear scan beats building an index
                .retain(|track| !preview.tiles.iter().any(|tile| tile.id == track.id));
        } else if preview.offset == offset {
            return;
        }

        let preview = &mut self.render.anim.swipe;
        preview.offset = offset;

        let mut ids = crate::state::IdLookups::default();

        for tile in &preview.tiles {
            let Some(at) = ids.find(&self.surfaces, tile.id) else {
                continue;
            };
            let surface = &mut self.surfaces[at];

            let shift = offset + tile.entrance;
            let path = Path::Slide {
                from: shift,
                to: shift,
                base: Some(tile.base),
                clip: Some(clip),
            };

            let visual = path.visual(0.0, None);

            if surface.visual != visual {
                let old = surface.visual.map(|old| old.visible()).or(surface.rect);
                let next = visual.map(|next| next.visible());
                damage_slide(&mut self.dirty, old, next, self.render.gpu.is_some());
                surface.visual = visual;
            }
        }
    }

    fn end_workspace_preview(&mut self, end: PreviewEnd) {
        let Some(clip) = self.render.anim.swipe.clip.take() else {
            return;
        };

        let offset = self.render.anim.swipe.offset;
        self.render.anim.swipe.commit = (end == PreviewEnd::Commit).then_some((offset, clip));
        self.render.anim.swipe.target = None;
        let clock = (end == PreviewEnd::AnimateBack)
            .then(|| {
                self.render.anim.clock(
                    self.render.anim.settings.workspace,
                    stilra_sys::time::monotonic_ns(),
                )
            })
            .flatten();

        let mut ids = crate::state::IdLookups::default();

        for tile in self.render.anim.swipe.tiles.drain(..) {
            let Some(at) = ids.find(&self.surfaces, tile.id) else {
                continue;
            };
            let surface = &mut self.surfaces[at];

            if let Some(clock) = clock {
                self.render.anim.tracks.push(Track {
                    id: tile.id,
                    kind: "workspace",
                    clock,
                    path: Path::Slide {
                        from: offset + tile.entrance,
                        to: tile.entrance,
                        base: Some(tile.base),
                        clip: Some(clip),
                    },
                    hold_until: None,
                });
            } else {
                if let Some(old) = surface.visual.take() {
                    self.dirty.window(surface, old.tile, old.visible());
                }

                if let Some(rect) = surface.rect {
                    self.dirty.window(surface, rect, rect);
                }
            }
        }
    }
}

fn damage_slide(dirty: &mut Damage, old: Option<Rect>, next: Option<Rect>, gpu: bool) {
    // Keep software's rectangle-level occlusion and import skips.
    if gpu
        && let (Some(old), Some(next)) = (old, next)
        && old.y == next.y
        && old.h == next.h
        && !old.clip(next).is_empty()
    {
        dirty.add(old.union(next));
        return;
    }

    for rect in old.into_iter().chain(next) {
        dirty.add(rect);
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
