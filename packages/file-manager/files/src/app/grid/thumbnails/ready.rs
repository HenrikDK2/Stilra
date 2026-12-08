//! Applies a finished tile, from either the image or the video lane.

use files_core::EntryId;
use files_ops::thumb::{Result, TileCache};

use super::App;

impl App {
    pub(super) fn tile_ready(&mut self, id: EntryId, result: Result) {
        let thumbs = &mut self.thumbnails;

        match result {
            Result::Finished(ready) => {
                if let Some(ready) = &ready {
                    self.trace.emit(format_args!(
                        "files-thumbnail hit={} ns={}",
                        u8::from(ready.hit),
                        ready.elapsed
                    ));
                    let viewport = self.layout.list;
                    let visible = self.list.entries.visible();

                    for index in viewport.visible(visible.len(), self.list.scroll) {
                        if visible[index] == id {
                            let tile = viewport.cell(index, self.list.scroll);
                            self.damage.add(tile.intersection(viewport.area()));
                            break;
                        }
                    }
                }

                thumbs.tiles.insert(id, ready.map(|ready| ready.tile));
            }
            Result::Excluded => {
                thumbs.excluded = true;
                thumbs.tiles = TileCache::default();
                self.damage.add(self.layout.list.area());
            }
            Result::Cancelled => {}
        }
    }
}
