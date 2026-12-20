//! Seek binary: keyboard overlay for apps, filenames and arithmetic.
use std::os::fd::AsFd;

use stilra_app::{
    Size,
    overlay::{ActiveField, Overlay},
    result_artwork::Worker,
};
use stilra_desktop::search::Search;

mod model;
mod motion;
mod results;
mod view;

const MATCH_LIMIT: usize = 8;
const SIZE: Size = Size::new(560, 272);

fn main() {
    // PERF: cap glibc malloc arenas before search/artwork worker threads allocate.
    stilra_sys::memory::tune_heap(2);
    stilra_app::command("stilra-seek", run);
}

fn run() -> stilra_app::overlay::Result<()> {
    let search = Search::start(MATCH_LIMIT)?;
    let artwork = Worker::start(32)?;
    let mut seek = model::Seek::new(&search, &artwork);

    let mut overlay = Overlay::dialog("stilra-seek", SIZE)
        .top_fraction(0.25)
        .animation_frames()
        .wake_on(search.as_fd())
        .wake_on(artwork.as_fd());
    if let Some(fd) = artwork.changes_fd() {
        overlay = overlay.wake_on(fd);
    }
    let (_, token) = overlay.run_edit_timed(
        &mut seek,
        view::Layout::new,
        (model::Seek::input, view::hit),
        model::Seek::update,
        (view::paint, |seek, _| {
            let editing = !seek.closing();
            Some(
                ActiveField::new(&mut seek.query)
                    .editing(editing)
                    .allow_export(true),
            )
        }),
    )?;

    if let Some(action) = seek.action.take() {
        action.launch(token.as_deref())?;
    }

    Ok(())
}
