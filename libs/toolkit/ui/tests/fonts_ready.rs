//! A glyph the configured font lacks resolves on its own: the host is woken, no input needed.

use std::sync::mpsc;
use std::time::Duration;
use stilra_font::FontIndex;
use stilra_ui::Text;
use stilra_ui::text::Style;

#[test]
fn fallback_faces_wake_the_host_without_further_input() {
    let index = FontIndex::discover();
    let Some(path) = ["Noto Sans", "DejaVu Sans", "Inter", "FreeSans"]
        .into_iter()
        .find_map(|family| index.resolve(family, "Regular").map(|path| path.to_owned()))
    else {
        eprintln!("no system font");
        return;
    };
    let path = path.to_string_lossy().into_owned();
    let mut text = Text::new(&path, &path);
    let (ready, woken) = mpsc::channel();
    let style = Style::new(14, 400);

    text.set_fonts_ready(move || {
        let _ = ready.send(());
    });

    // A character outside the configured file starts the worker; the first paint returns
    // at once with what the file can draw.
    text.measure("\u{4e2d}", style);

    assert!(text.fonts_pending());
    assert!(woken.recv_timeout(Duration::from_secs(20)).is_ok());

    // The next paint adopts the faces and the cached label is rebuilt.
    text.measure("\u{4e2d}", style);

    assert!(!text.fonts_pending());
}
