use super::*;

#[test]
fn scroll_releases_row_focus() {
    let data = online();
    let mut view = View {
        viewport: Rect::new(0, 0, 320, 100),
        max: 500,
        animate: Some(false),
        ..Default::default()
    };
    view.target(Rect::new(0, 0, 200, 30), Hit::Open(Page::Join));
    press(&mut view, 15, &data);
    assert!(view.focus.is_some());
    view.pointer(
        (0., 0.),
        PointerEvent::Scroll {
            vertical: 100.,
            horizontal: 0.,
            notches: (0., 5.),
            source: stilra_wlclient::seat::ScrollSource::Wheel,
            stop: (false, false),
            mods: Default::default(),
            time: 1,
        },
        &data,
    );
    assert!(view.offset > 0);
    assert!(view.focus.is_none());
}

#[test]
fn unaccepted_join_keeps_field() {
    let mut view = View::default();
    let data = online();
    view.navigate(Page::Join);
    view.field = Field::plain("8056c2e21c000001");
    let Some(Effect::Command(command)) = press(&mut view, 28, &data) else {
        panic!("missing join")
    };

    let mut service = crate::zerotier::Service {
        pending: Some(Command::Start),
        ..Default::default()
    };
    service.submit(&mut view, command.clone());
    assert!(view.page == Page::Join);
    assert_eq!(view.field.value(), "8056c2e21c000001");
    service.pending = None;
    service.submit(&mut view, command);
    assert!(view.page == Page::Join);
    assert_eq!(view.field.value(), "8056c2e21c000001");
}
