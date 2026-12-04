use crate::{
    action::Direction,
    layout::{Layout, Rect},
};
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
    w: i32,
    h: i32,
}
impl Desktop {
    pub fn new(layouts: Vec<Layout>, w: i32, h: i32) -> Self {
        assert!(!layouts.is_empty());
        Self {
            spaces: Default::default(),
            active: 0,
            layouts,
            w,
            h,
        }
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
    fn retile(&mut self, workspace: usize) {
        let s = &mut self.spaces[workspace];
        self.layouts[s.layout].arrange(self.w, self.h, s.tiled(), |i, r| s.windows[i].rect = r);
    }
    pub fn next_window(&self) -> Rect {
        let s = &self.spaces[self.active];
        let mut rect = Rect::default();
        self.layouts[s.layout].arrange(self.w, self.h, s.tiled() + 1, |i, r| {
            if i == 0 {
                rect = r
            }
        });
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
    pub fn insert(&mut self, id: u32, rule: Option<&crate::config::App>) {
        self.insert_with_geometry(id, rule, None);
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
                rect: geometry
                    .map(|r| bounded(r, self.w, self.h))
                    .unwrap_or_default(),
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
        w.rect = bounded(r, self.w, self.h);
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
            let w = self.spaces[self.active].remove(id).unwrap();
            let dest = &mut self.spaces[i];
            dest.index = if w.floating { dest.windows.len() } else { 0 };
            dest.windows.insert(dest.index, w);
            self.retile(i);
            self.retile(self.active)
        }
    }
    pub fn navigate(&mut self, d: Direction, swap: bool) {
        let s = &mut self.spaces[self.active];
        if s.windows.get(s.index).is_some_and(|w| w.fullscreen) {
            return;
        }
        let n = s.windows.len();
        let Some(origin) = s.windows.get(s.index).map(|w| w.rect) else {
            if !swap {
                s.index = 0;
            }
            return;
        };
        if swap && s.windows[s.index].floating {
            let mut r = origin;
            match d {
                Direction::Left => r.x -= self.w / 20,
                Direction::Right => r.x += self.w / 20,
                Direction::Up => r.y -= self.h / 20,
                Direction::Down => r.y += self.h / 20,
            }
            let id = s.windows[s.index].id;
            self.place(id, r);
            return;
        }
        let next = (0..n)
            .filter_map(|i| {
                let r = s.windows[i].rect;
                let aligned_x = r.x < origin.x + origin.w && origin.x < r.x + r.w;
                let aligned_y = r.y < origin.y + origin.h && origin.y < r.y + r.h;
                let (gap, overlap) = match d {
                    Direction::Left => (origin.x - (r.x + r.w), aligned_y),
                    Direction::Right => (r.x - (origin.x + origin.w), aligned_y),
                    Direction::Up => (origin.y - (r.y + r.h), aligned_x),
                    Direction::Down => (r.y - (origin.y + origin.h), aligned_x),
                };
                let dx = 2 * i64::from(r.x - origin.x) + i64::from(r.w - origin.w);
                let dy = 2 * i64::from(r.y - origin.y) + i64::from(r.h - origin.h);
                let ahead = match d {
                    Direction::Left => dx < 0,
                    Direction::Right => dx > 0,
                    Direction::Up => dy < 0,
                    Direction::Down => dy > 0,
                };
                let floating = s.windows[i].floating || s.windows[s.index].floating;
                ((gap >= 0 || floating && ahead) && !(swap && floating) && i != s.index).then_some(
                    (
                        !overlap,
                        if overlap { gap.max(0) } else { 0 },
                        dx as i128 * i128::from(dx) + dy as i128 * i128::from(dy),
                        i,
                    ),
                )
            })
            .min();
        if let Some((_, _, _, i)) = next {
            if swap {
                let destination = s.windows[i].rect;
                s.windows.swap(s.index, i);
                s.windows[i].rect = destination;
                s.windows[s.index].rect = origin;
            }
            let id = s.windows[i].id;
            self.focus(id)
        }
    }
}

fn bounded(mut r: Rect, width: i32, height: i32) -> Rect {
    r.x =
        r.x.clamp(32.min(r.w).min(width) - r.w, width - 32.min(r.w).min(width));
    r.y = r.y.clamp(
        32.min(r.h).min(height) - r.h,
        height - 32.min(r.h).min(height),
    );
    r
}
