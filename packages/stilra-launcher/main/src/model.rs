use std::{ops::ControlFlow, path::PathBuf};

use stilra_app::{
    SCROLL_FRAME_NS, ScrollDriver,
    overlay::{Input, MenuExit},
    result_artwork::Worker,
    text_field,
    ui::TextEdit,
    wl::{BUTTON_LEFT, KeyMods, PointerEvent, monotonic_ns},
};

use stilra_desktop::{
    arithmetic::calculate,
    search::{Matches, Search},
};
use stilra_keymap::keysyms::{DOWN, ESCAPE, KP_ENTER, RETURN, UP};

use crate::{
    motion::Motion,
    results::{Action, ArtCache, Results},
    view::{self, Layout},
};

// One revision has one slot per possible row and a separate calculator action.
pub const COPY: usize = 2 * crate::MATCH_LIMIT;
const STRIDE: usize = (COPY + 1).next_power_of_two();

#[derive(Clone, Copy, PartialEq, Eq)]
enum Intent {
    Editing,
    WaitingToOpen { containing_folder: bool },
    Closing,
}

pub struct Seek<'a> {
    pub query: TextEdit,
    pub selected: usize,
    pub scroll: i32,
    pub searching: bool,
    pub answer: Option<String>,
    pub motion: Motion,
    pub results: Results,
    pub art: ArtCache,
    pub action: Option<Action>,
    search: &'a Search,
    artwork: &'a Worker,
    home: PathBuf,
    last_query: String,
    generation: u64,
    hit_revision: usize,
    scrolling: ScrollDriver,
    // Updates receive fresh results without the input callback's layout.
    layout: Layout,
    dirty: bool,
    intent: Intent,
    selected_by_user: bool,
    modifiers: KeyMods,
}

impl<'a> Seek<'a> {
    pub fn new(search: &'a Search, artwork: &'a Worker) -> Self {
        Self {
            query: TextEdit::default(),
            selected: 0,
            scroll: 0,
            searching: false,
            answer: None,
            motion: Motion::new(view::QUERY_HEIGHT),
            results: Results::default(),
            art: ArtCache::default(),
            action: None,
            search,
            artwork,
            home: std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default(),
            last_query: String::new(),
            generation: 0,
            hit_revision: 0,
            scrolling: ScrollDriver::default(),
            layout: Layout::new(crate::SIZE),
            dirty: true,
            intent: Intent::Editing,
            selected_by_user: false,
            modifiers: KeyMods::NONE,
        }
    }

    pub fn input(&mut self, input: Input, layout: &Layout) {
        if self.closing() {
            return;
        }

        let now = monotonic_ns();
        self.layout = *layout;
        self.sync_query(now);

        match input {
            Input::Key(key) => match key.sym {
                ESCAPE => self.intent = Intent::Closing,
                RETURN | KP_ENTER => self.accept(key.mods.held() == KeyMods::CTRL),
                // Retained rows belong to the previous query. Enter may wait for
                // new results, but navigation must not pin an obsolete file.
                DOWN | UP if self.results.stale => {}
                DOWN if self.selected + 1 < self.results.rows.len() => {
                    self.select(self.selected + 1, now);
                }
                UP if self.selected > 0 => self.select(self.selected - 1, now),
                _ => {
                    if text_field::key(&mut self.query, key) {
                        self.dirty = true;
                        self.sync_query(now);
                    }
                }
            },
            Input::Pointer(_) if self.results.stale => {}
            Input::Pointer(PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            }) => {
                if let Some(action) = view::hit(self, layout, x, y).action() {
                    if self.answer.is_none() {
                        self.select(action % STRIDE, now);
                    }

                    self.accept(false);
                }
            }
            Input::Pointer(event @ PointerEvent::Scroll { .. }) => {
                let max = self.scroll_limit();
                self.dirty |=
                    self.scrolling
                        .input(&mut self.scroll, max, self.motion.animate_scroll, event);
                self.selected_by_user = true;
            }
            Input::Pointer(_) => {}
        }
    }

    pub fn action_hint(&self) -> &'static str {
        if self.modifiers == KeyMods::CTRL
            && self.results.containing_folder(self.selected).is_some()
        {
            "Open folder"
        } else {
            "Open"
        }
    }

    pub fn update(&mut self, mods: KeyMods) -> ControlFlow<MenuExit, (bool, Option<u64>)> {
        let now = monotonic_ns();

        if !self.closing() {
            self.sync_query(now);
            if let Some(matches) = self.search.take() {
                self.receive_matches(matches, now);
            }
            let held = mods.held();
            self.dirty |= (self.modifiers == KeyMods::CTRL) != (held == KeyMods::CTRL);
            self.modifiers = held;
            self.dirty |= self.art.update(self.artwork, &self.results, self.selected);

            if let Intent::WaitingToOpen { containing_folder } = self.intent {
                self.accept(containing_folder);
            }
        }

        if self.closing() {
            let activation = self.action.as_ref().and_then(Action::activation_id);
            return ControlFlow::Break(activation.map_or(MenuExit::Dismiss, MenuExit::Activate));
        }

        let deadline = self.motion.update(now);
        let max = self.scroll_limit();
        let (scrolled, gliding) =
            self.scrolling
                .tick(&mut self.scroll, max, self.motion.animate_scroll, now);
        let deadline = deadline.or(gliding.then_some(now + SCROLL_FRAME_NS));

        ControlFlow::Continue((std::mem::take(&mut self.dirty) || scrolled, deadline))
    }

    pub fn pointer_id(&self, index: usize) -> usize {
        debug_assert!(index <= COPY);
        self.hit_revision.wrapping_mul(STRIDE) + index
    }

    pub fn closing(&self) -> bool {
        self.intent == Intent::Closing
    }

    fn sync_query(&mut self, now: u64) {
        let query = self.query.value().trim();

        if query == self.last_query {
            return;
        }

        let height = view::content_height(self);
        self.last_query.clear();
        self.last_query.push_str(query);
        self.answer = calculate(query);
        self.searching = !query.is_empty() && self.answer.is_none();
        self.generation = self.search.query(if self.searching { query } else { "" });

        // Keep showing the previous rows until this query's first matches arrive, so a
        // refilter that leaves the same item on top never paints a frame without it.
        self.results.stale = self.searching && !self.results.rows.is_empty();

        if !self.results.stale {
            self.hit_revision = self.hit_revision.wrapping_add(1);
            self.results = Results::default();
        }

        self.selected = 0;
        self.scroll = 0;
        self.scrolling = ScrollDriver::default();
        self.intent = Intent::Editing;
        self.selected_by_user = false;
        self.changed_height(height, now);
        self.dirty = true;
    }

    fn receive_matches(&mut self, matches: Matches, now: u64) {
        if matches.generation != self.generation {
            return;
        }

        let height = view::content_height(self);

        let arrived = !matches.apps.is_empty() || !matches.files.is_empty();
        let top_changed = self.results.rows.is_empty() || !self.results.same_top(&matches);

        if arrived && top_changed {
            self.motion.select(now);
        }

        let searching = std::mem::replace(&mut self.searching, matches.scanning);
        self.dirty |= self.modifiers == KeyMods::CTRL && self.results.stale;
        self.results.stale = false;

        if self.selected_by_user && self.results.is_path(self.selected) {
            if let Some(selected) = self.results.path_index(self.selected, &matches) {
                self.scroll = (self.scroll
                    + (selected as i32 - self.selected as i32) * view::ROW_HEIGHT)
                    .max(0);
                self.selected = selected;
            } else if matches.scanning {
                self.results.stale = true;
                return;
            } else {
                // A pending Enter belonged to the vanished path, never its replacement.
                self.selected = 0;
                self.selected_by_user = false;
                self.scroll = 0;
                self.scrolling = ScrollDriver::default();
                self.intent = Intent::Editing;
            }
        }

        let changed = self.results.update(matches, &self.home);

        if changed {
            self.hit_revision = self.hit_revision.wrapping_add(1);
        }

        self.changed_height(height, now);
        self.dirty |= changed || searching != self.searching;
    }

    fn changed_height(&mut self, before: i32, now: u64) {
        if before != view::content_height(self) {
            self.motion.resize(self.motion.height(before), now);
            self.dirty = true;
        }
    }

    fn scroll_limit(&self) -> i32 {
        self.layout
            .grid(view::content_height(self))
            .max_scroll(self.results.rows.len())
    }

    fn select(&mut self, index: usize, now: u64) {
        self.selected = index;
        self.selected_by_user = true;
        let grid = self.layout.grid(view::content_height(self));
        let max = grid.max_scroll(self.results.rows.len());
        self.scrolling.reveal(
            &mut self.scroll,
            max,
            self.motion.animate_scroll,
            now,
            |goal| grid.reveal(index, goal),
        );
        self.motion.select(now);
        self.dirty = true;
    }

    fn accept(&mut self, containing_folder: bool) {
        self.action = if let Some(answer) = &self.answer {
            Some(Action::Copy(answer.clone()))
        } else if self.results.stale {
            None
        } else {
            self.results.action(self.selected, containing_folder)
        };
        self.intent = if self.action.is_some() {
            Intent::Closing
        } else if self.searching {
            Intent::WaitingToOpen { containing_folder }
        } else {
            Intent::Editing
        };
    }
}

#[cfg(test)]
mod tests;
