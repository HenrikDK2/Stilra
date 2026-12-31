//! Applies a finished tile, from either the image or the video lane.

use files_core::EntryId;
use files_ops::thumb::Result;

use files_app_state::{App, Host};

pub(super) trait TileReadyImpl {
    fn tile_ready(&mut self, id: EntryId, result: Result);
}

impl<D: Host> TileReadyImpl for App<D> {
    fn tile_ready(&mut self, id: EntryId, result: Result) {
        let thumbs = &mut self.thumbnails;

        let program = matches!(result, Result::Program);
        match result {
            Result::Finished(ready) => {
                if let Some(ready) = &ready {
                    self.trace.emit(format_args!(
                        "files-thumbnail hit={} ns={}",
                        u8::from(ready.hit),
                        ready.elapsed
                    ));
                } else if thumbs.tiles.get(id).is_none() {
                    thumbs.tiles.insert(id, None);
                    return;
                }
                thumbs.tiles.insert(id, ready.map(|ready| ready.tile));
            }
            Result::Program => thumbs.tiles.remove(id),
            Result::Excluded => {
                thumbs.reset();
                thumbs.excluded = true;
                self.damage.add(self.layout.list.area());
                return;
            }
            Result::Settling(deadline) => return thumbs.video.defer(deadline),
            Result::Cancelled => return,
        }

        let viewport = self.layout.list;
        let visible = self.list.entries.visible();
        if let Some(index) = viewport
            .visible(visible.len(), self.list.scroll)
            .find(|&index| visible[index] == id)
        {
            if program {
                thumbs.programs.insert(id, index);
            }
            let tile = viewport.cell(index, self.list.scroll);
            self.damage.add(tile.intersection(viewport.area()));
        }
    }
}
