use super::*;
use crate::{
    model::{Context, Purpose},
    source::SOURCE_WINDOW,
};
use stilra_ui::scroll::thumb;

#[test]
fn grabbing_the_painted_thumb_stops_glide_without_seeking() {
    let catalog = Catalog::default();
    let mut model = Model::new(Context {
        purpose: Purpose::ScreenCast,
        app_id: String::new(),
        types: SOURCE_WINDOW,
        remember: false,
    });
    let mut layout = Layout::new(1024, 768, &model, &catalog);
    layout.max_scroll = 1_000_003;
    layout.scroll = 300_003;
    model.scroll = layout.scroll;
    model
        .scrolling
        .step(&mut model.scroll, layout.max_scroll, true, 0, 100.);
    assert!(model.scrolling.animating());

    let track = layout.scrollbar;
    let thumb = thumb::bounds(track, layout.scroll, layout.max_scroll).unwrap();
    let mut state = PickerPointer::default();
    let mut send = |model: &mut Model, event| pointer(model, &catalog, &layout, &mut state, event);
    let x = track.x;
    let y = thumb.bottom() - 1;
    assert_eq!(send(&mut model, Pointer::Down(x, y)), Reply::Redraw);
    assert!(!model.scrolling.animating());
    assert_eq!(model.scroll, layout.scroll);
    assert_eq!(send(&mut model, Pointer::Move(x, y)), Reply::None);

    send(&mut model, Pointer::Move(x, track.y + thumb.height - 1));
    assert_eq!(model.scroll, 0);
    send(&mut model, Pointer::Move(x, track.bottom() - 1));
    assert_eq!(model.scroll, layout.max_scroll);
    send(&mut model, Pointer::Move(x, y));
    assert_eq!(model.scroll, layout.scroll);
    send(&mut model, Pointer::Up(x, y));
    assert!(model.scrollbar_drag.is_none());

    let seek = track.y + track.height / 2;
    send(&mut model, Pointer::Down(x, seek));
    assert_eq!(
        model.scroll,
        (layout.max_scroll as f64 * f64::from(seek - track.y) / f64::from(track.height)).round()
            as i32
    );
    send(&mut model, Pointer::Leave);
    assert!(model.scrollbar_drag.is_none());
}
