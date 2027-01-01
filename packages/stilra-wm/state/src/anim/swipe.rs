//! The windows of a finger-driven workspace slide.

use wm_core_api::layout::Rect;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PreviewEnd {
    Commit,
    Restore,
    AnimateBack,
}

pub struct Tile {
    pub id: u32,
    pub base: Rect,
    pub entrance: i32,
}

#[derive(Default)]
pub struct Preview {
    pub tiles: Vec<Tile>,
    pub target: Option<usize>,
    pub offset: i32,
    pub clip: Option<Rect>,
    pub commit: Option<(i32, Rect)>,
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
