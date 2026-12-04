mod navigation;
use crate::floating::bounded;
use crate::layout::{Layout, Rect};
#[derive(Clone, Copy)]
struct Window {
    id: u32,
    fullscreen: bool,
    floating: bool,
    slot: usize,
    saved: Option<Rect>,
    rect: Rect,
}
#[derive(Default)]
struct Workspace {
    windows: Vec<Window>,
    index: usize,
    layout: usize,
    floating_mode: bool,
}
impl Workspace {
    fn tiled(&self) -> usize {
        self.windows.partition_point(|w| !w.floating)
    }
    fn remove(&mut self, id: u32) -> Option<Window> {
        let i = self.windows.iter().position(|v| v.id == id)?;
        let win = self.windows.remove(i);
        if i < self.index {
            self.index -= 1
        }
        if self.index >= self.windows.len() {
            self.index = 0
        }
        Some(win)
    }
}
pub struct Desktop {
    spaces: [Workspace; 10],
    active: usize,
    layouts: Vec<Layout>,
    area: Rect,
}
impl Desktop {
    pub fn new(layouts: Vec<Layout>, w: i32, h: i32) -> Self {
        assert!(!layouts.is_empty());
        Self {
            spaces: Default::default(),
            active: 0,
            layouts,
            area: Rect::new(0, 0, w, h),
        }
    }

    pub fn active_workspace(&self) -> usize {
        self.active
    }

    pub fn floating_mode(&self, workspace: usize) -> bool {
        self.spaces[workspace].floating_mode
    }

    pub fn workspace_windows(
        &self,
        workspace: usize,
    ) -> impl ExactSizeIterator<Item = (u32, Rect)> + '_ {
        self.spaces[workspace]
            .windows
            .iter()
            .map(|w| (w.id, w.rect))
    }

    pub fn set_workspace_mode(&mut self, workspace: usize, floating: bool) {
        let s = &mut self.spaces[workspace];
        if s.floating_mode == floating {
            return;
        }
        s.floating_mode = floating;
        for (i, w) in s.windows.iter_mut().enumerate() {
            if w.floating != floating {
                if floating {
                    w.slot = i;
                    w.rect = w.saved.unwrap_or(w.rect);
                } else {
                    w.saved = Some(w.rect);
                }
                w.floating = floating;
            }
        }
        self.retile(workspace);
    }

    pub fn replace_layouts(&mut self, layouts: Vec<Layout>) {
        for space in &mut self.spaces {
            let name = &self.layouts[space.layout].name;
            space.layout = layouts.iter().position(|l| &l.name == name).unwrap_or(0);
        }
        self.layouts = layouts;
        for i in 0..self.spaces.len() {
            self.retile(i)
        }
    }
    pub fn usable_area(&self) -> Rect {
        self.area
    }

    pub fn set_usable_area(&mut self, area: Rect) {
        if area == self.area {
            return;
        }
        let old = self.area;
        self.area = area;
        for i in 0..self.spaces.len() {
            for window in &mut self.spaces[i].windows {
                if window.floating {
                    window.rect = relocate(window.rect, old, area);
                }
                if let Some(saved) = &mut window.saved {
                    *saved = relocate(*saved, old, area);
                }
            }
            self.retile(i);
        }
    }

    fn retile(&mut self, workspace: usize) {
        let s = &mut self.spaces[workspace];
        self.layouts[s.layout].arrange(self.area.w, self.area.h, s.tiled(), |i, mut r| {
            r.x += self.area.x;
            r.y += self.area.y;
            s.windows[i].rect = r;
        });
    }
    pub fn next_window(&self) -> Rect {
        let s = &self.spaces[self.active];
        let mut rect = Rect::default();
        self.layouts[s.layout].arrange(self.area.w, self.area.h, s.tiled() + 1, |i, r| {
            if i == 0 {
                rect = r
            }
        });
        rect.x += self.area.x;
        rect.y += self.area.y;
        rect
    }
    pub fn cycle_layout(&mut self, forward: bool) {
        let n = self.layouts.len();
        let s = &mut self.spaces[self.active];
        s.layout = (s.layout + if forward { 1 } else { n - 1 }) % n;
        self.retile(self.active);
    }
    pub fn reserve(&mut self, total: usize) {
        for s in &mut self.spaces {
            s.windows.reserve(total.saturating_sub(s.windows.len()))
        }
    }
    pub fn insert_with_geometry(
        &mut self,
        id: u32,
        rule: Option<&crate::config::App>,
        geometry: Option<Rect>,
    ) {
        let target = rule.and_then(|r| r.workspace).unwrap_or(self.active);
        let silent = rule.is_some_and(|r| r.silent);
        if !silent {
            self.active = target;
        }
        let s = &mut self.spaces[target];
        let slot = if geometry.is_some() {
            if silent { s.tiled() } else { s.windows.len() }
        } else {
            0
        };
        let index = if silent && (target == self.active || !s.windows.is_empty()) {
            s.index + usize::from(slot <= s.index)
        } else {
            slot
        };
        s.windows.insert(
            slot,
            Window {
                id,
                fullscreen: false,
                floating: geometry.is_some(),
                slot: 0,
                saved: None,
                rect: geometry.map(|r| bounded(r, self.area)).unwrap_or_default(),
            },
        );
        s.index = index;
        self.retile(target)
    }
    pub fn remove(&mut self, id: u32) {
        for (i, s) in self.spaces.iter_mut().enumerate() {
            if s.remove(id).is_some() {
                self.retile(i);
                break;
            }
        }
    }

    pub fn workspace_of(&self, id: u32) -> Option<usize> {
        self.spaces
            .iter()
            .position(|space| space.windows.iter().any(|w| w.id == id))
    }

    pub fn tiled(&self, id: u32) -> bool {
        self.spaces
            .iter()
            .any(|space| space.windows[..space.tiled()].iter().any(|w| w.id == id))
    }
    pub fn current(&self) -> Option<u32> {
        let s = &self.spaces[self.active];
        Some(s.windows.get(s.index)?.id)
    }
    pub fn fullscreen(&self, id: u32) -> bool {
        self.spaces
            .iter()
            .flat_map(|s| &s.windows)
            .any(|w| w.id == id && w.fullscreen)
    }
    pub fn set_fullscreen(&mut self, id: u32, on: bool) {
        if let Some(window) = self
            .spaces
            .iter_mut()
            .flat_map(|s| &mut s.windows)
            .find(|w| w.id == id)
        {
            window.fullscreen = on;
        }
    }
    pub fn toggle(&mut self) {
        let s = &mut self.spaces[self.active];
        if let Some(w) = s.windows.get_mut(s.index) {
            w.fullscreen = !w.fullscreen
        }
    }
    pub fn rect(&self, id: u32) -> Option<Rect> {
        self.spaces[self.active]
            .windows
            .iter()
            .find(|w| w.id == id)
            .map(|w| w.rect)
    }
    pub fn stack(&self) -> impl Iterator<Item = u32> + '_ {
        let s = &self.spaces[self.active];
        s.windows[s.tiled()..].iter().map(|w| w.id)
    }
    pub fn floating(&self, id: u32) -> bool {
        self.stack().any(|w| w == id)
    }
    pub fn focus(&mut self, id: u32) {
        let s = &mut self.spaces[self.active];
        if let Some(i) = s.windows.iter().position(|w| w.id == id) {
            if s.windows[i].floating {
                s.windows[i..].rotate_left(1);
                s.index = s.windows.len() - 1;
            } else {
                s.index = i;
            }
        }
    }
    pub fn set_float(&mut self, id: u32, floating: bool, initial: Rect) -> bool {
        let s = &mut self.spaces[self.active];
        let Some(i) = s
            .windows
            .iter()
            .position(|w| w.id == id && w.floating != floating)
        else {
            return false;
        };
        let mut w = s.windows.remove(i);
        w.floating = floating;
        if floating {
            w.slot = i;
            w.rect = w.saved.unwrap_or(initial);
            s.index = s.windows.len();
        } else {
            w.saved = Some(w.rect);
            s.index = w.slot.min(s.tiled());
        }
        s.windows.insert(s.index, w);
        self.retile(self.active);
        true
    }
    pub fn place(&mut self, id: u32, r: Rect) {
        let Some(w) = self.spaces[self.active]
            .windows
            .iter_mut()
            .find(|w| w.id == id && w.floating)
        else {
            return;
        };
        w.rect = bounded(r, self.area);
    }
    pub fn switch(&mut self, i: usize) {
        if i < 10 {
            self.active = i;
            let dest = &mut self.spaces[i];
            if dest.index >= dest.windows.len() {
                dest.index = 0;
            }
        }
    }
    pub fn send(&mut self, i: usize) {
        if i >= 10 || i == self.active {
            return;
        }
        if let Some(id) = self.current() {
            let mut w = self.spaces[self.active].remove(id).unwrap();
            let dest = &mut self.spaces[i];
            w.floating |= dest.floating_mode;
            dest.index = if w.floating { dest.windows.len() } else { 0 };
            dest.windows.insert(dest.index, w);
            self.retile(i);
            self.retile(self.active)
        }
    }
}

// Keep fully visible floating windows inside the new work area where they fit.
// Preserve deliberate off-screen placement relative to the old usable origin.
fn relocate(rect: Rect, old: Rect, area: Rect) -> Rect {
    let mut moved = rect;
    moved.x += area.x - old.x;
    moved.y += area.y - old.y;
    if rect.clip(old) == rect {
        moved.x = moved.x.min(area.x + (area.w - rect.w).max(0));
        moved.y = moved.y.min(area.y + (area.h - rect.h).max(0));
    }
    bounded(moved, area)
}
