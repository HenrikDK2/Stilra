use std::{ops::ControlFlow, path::PathBuf};

use stilra_app::{
    overlay::{Input, MenuExit},
    result_artwork::Worker,
    text_field,
    ui::TextEdit,
    wl::{BUTTON_LEFT, PointerEvent, monotonic_ns},
};

use stilra_desktop::{arithmetic::calculate, search::Search};
use stilra_keymap::keysyms::{DOWN, ESCAPE, KP_ENTER, RETURN, UP};

use crate::{
    motion::Motion,
    results::{Action, ArtCache, Results},
    view::{self, Layout},
};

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
    fraction: f64,
    dirty: bool,
    pending_enter: bool,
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
            fraction: 0.0,
            dirty: true,
            pending_enter: false,
        }
    }

    pub fn input(&mut self, input: Input, layout: &Layout) {
        if self.motion.closing() {
            return;
        }

        let now = monotonic_ns();
        self.sync_query(now);
        self.receive_matches(now);

        match input {
            Input::Key(key) => match key.sym {
                ESCAPE => self.motion.close(now),
                RETURN | KP_ENTER => self.accept(now),
                DOWN if self.selected + 1 < self.results.rows.len() => {
                    self.select(self.selected + 1, layout, now);
                }
                UP if self.selected > 0 => self.select(self.selected - 1, layout, now),
                _ => {
                    if text_field::key(&mut self.query, key) {
                        self.dirty = true;
                        self.sync_query(now);
                    }
                }
            },
            Input::Pointer(PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            }) => {
                if let Some(action) = view::hit(self, layout, x, y).action() {
                    if self.answer.is_none() {
                        self.select(action % 32, layout, now);
                    }

                    self.accept(now);
                }
            }
            Input::Pointer(PointerEvent::Scroll { vertical }) => {
                let scroll = layout.grid(self, view::content_height(self)).scroll_by(
                    self.results.rows.len(),
                    self.scroll,
                    vertical,
                    &mut self.fraction,
                );
                self.dirty |= self.scroll != scroll;
                self.scroll = scroll;
            }
            Input::Pointer(_) => {}
        }
    }

    pub fn update(&mut self) -> ControlFlow<MenuExit, (bool, Option<u64>)> {
        let now = monotonic_ns();

        if !self.motion.closing() {
            self.sync_query(now);
            self.receive_matches(now);
            self.dirty |= self.art.update(self.artwork, &self.results, self.selected);

            if self.pending_enter {
                self.accept(now);
            }
        } else {
            // Clear outstanding readiness even while the closing animation is running.
            self.search.take();
            let _ = self.artwork.drain(|_| {});
        }

        let (moving, deadline) = self.motion.update(now);

        if self.motion.finished() {
            let activation = self.action.as_ref().and_then(Action::activation_id);
            return ControlFlow::Break(activation.map_or(MenuExit::Dismiss, MenuExit::Activate));
        }

        ControlFlow::Continue((std::mem::take(&mut self.dirty) || moving, deadline))
    }

    pub fn pointer_id(&self, index: usize) -> usize {
        (self.generation as usize).wrapping_mul(32) + index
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
        self.results = Results::default();
        self.selected = 0;
        self.scroll = 0;
        self.fraction = 0.0;
        self.pending_enter = false;
        self.changed_height(height, now);
    }

    fn receive_matches(&mut self, now: u64) {
        let Some(matches) = self.search.take() else {
            return;
        };

        if matches.generation != self.generation {
            return;
        }

        let height = view::content_height(self);

        if self.results.rows.is_empty() && (!matches.apps.is_empty() || !matches.files.is_empty()) {
            self.motion.select(now);
        }

        self.searching = matches.scanning;
        self.results.update(matches, &self.home);
        self.changed_height(height, now);
    }

    fn changed_height(&mut self, before: i32, now: u64) {
        if before != view::content_height(self) {
            self.motion.resize(self.motion.height(before), now);
        }

        self.dirty = true;
    }

    fn select(&mut self, index: usize, layout: &Layout, now: u64) {
        self.selected = index;
        self.scroll = layout
            .grid(self, view::content_height(self))
            .reveal(index, self.scroll);
        self.motion.select(now);
        self.dirty = true;
    }

    fn accept(&mut self, now: u64) {
        self.action = if let Some(answer) = &self.answer {
            Some(Action::Copy(answer.clone()))
        } else {
            self.results.action(self.selected)
        };
        self.pending_enter = self.action.is_none() && self.searching;

        if self.action.is_some() {
            self.motion.close(now);
        }
    }
}
