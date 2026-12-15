use std::os::fd::AsFd;

use stilra_app::{Size, overlay::Overlay, result_artwork::Worker};
use stilra_desktop::search::Search;

mod model;
mod motion;
mod results;
mod view;

const SIZE: Size = Size::new(560, 272);

fn main() {
    stilra_app::command("stilra-seek", run);
}

fn run() -> stilra_app::overlay::Result<()> {
    let search = Search::start(8)?;
    let artwork = Worker::start(32)?;
    let mut seek = model::Seek::new(&search, &artwork);

    let (_, token) = Overlay::dialog("stilra-seek", SIZE)
        .top_fraction(0.25)
        .animation_frames()
        .wake_on(search.as_fd())
        .wake_on(artwork.as_fd())
        .run_edit_timed(
            &mut seek,
            view::Layout::new,
            (model::Seek::input, view::hit),
            model::Seek::update,
            (view::paint, |seek, _| {
                let editing = !seek.closing();
                Some((&mut seek.query, editing, true))
            }),
        )?;

    if let Some(action) = seek.action.take() {
        action.launch(token.as_deref())?;
    }

    Ok(())
}
