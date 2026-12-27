use super::*;
#[test]
fn the_wheel_pans_when_zoomed_and_navigates_at_fit() {
    let (mut view, mut source) = open(false);
    let layout = layout();
    let geometry = view.geometry(&layout).unwrap();
    key(&mut view, &mut source, 0x31, false);
    let before = view.zoom.place(geometry, 0);
    view.input(&layout, &mut source, wheel(1.0, false));
    let after = view.zoom.place(geometry, 0);

    assert_eq!(view.selected, 0);
    assert_eq!(after.cy - before.cy, 72.0);
    key(&mut view, &mut source, 0x30, false);
    view.input(&layout, &mut source, wheel(1.0, false));
    assert_eq!(view.selected, 1);
}

#[test]
fn a_wheel_glide_pans_until_it_settles() {
    let (mut view, mut source) = open(true);
    let layout = layout();
    let geometry = view.geometry(&layout).unwrap();
    key(&mut view, &mut source, 0x31, false);
    view.advance(200_000_000);
    assert!(!view.animating());
    source.now.set(200_000_000);
    view.input(&layout, &mut source, wheel(1.0, false));
    assert!(view.animating());
    let start = view.zoom.place(geometry, 0).cy;
    view.advance(210_000_000);
    assert!(view.zoom.place(geometry, 0).cy > start);
    view.advance(900_000_000);
    assert!(!view.animating());
    assert_eq!(view.zoom.place(geometry, 0).cy - start, 72.0);
}

#[test]
fn ctrl_wheel_during_loading_does_not_change_picture() {
    let mut source = Source {
        now: Cell::new(0),
        glide: false,
    };
    let mut view = ImageView::embedded(vec!["a".into(), "b".into()], 0, &mut source);
    view.input(&layout(), &mut source, wheel(1.0, true));
    assert_eq!(view.selected, 0);
    view.input(&layout(), &mut source, wheel(1.0, false));
    assert_eq!(view.selected, 1);
}
