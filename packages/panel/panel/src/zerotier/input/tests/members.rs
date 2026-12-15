use super::*;
use panel_system::zerotier::Device;
use stilra_ui::{Scale, Shapes, Text, Theme, Widgets};

pub(super) fn render(view: &mut View, data: &Snapshot) {
    let area = Rect::new(0, 0, 308, view.height(data).min(420));
    let mut pixels = vec![0; (area.width * area.height) as usize];
    let mut text = Text::new("sans", "monospace");
    Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
        &mut pixels,
        area,
        Scale::ONE,
        |b| view.paint(b, area, area, data),
    );
}

#[test]
fn member_targets_follow_my_details_and_back_reveals_the_previous_member() {
    let mut data = online();
    let id = data.networks[0].id.clone();
    data.networks[0].devices = Some(
        (0..40)
            .map(|i| Device {
                id: format!("{i:010x}"),
                addresses: vec!["10.42.0.4".into(), "fd00::4".into()],
                ..Device::default()
            })
            .collect(),
    );
    let mut view = View {
        animate: Some(false),
        ..View::default()
    };
    render(&mut view, &data);
    assert_eq!(view.targets.len(), 3);
    press(&mut view, 15, &data);
    press(&mut view, 15, &data);
    press(&mut view, 28, &data);
    let network = Page::Details(id.clone(), None);
    assert!(view.page == network);
    render(&mut view, &data);
    assert!(view.targets[3].1 == Hit::Ids);
    assert_eq!(view.targets.len(), 44);
    press(&mut view, 103, &data);
    assert_eq!(view.offset, view.max);
    let last = Page::Details(id, Some("0000000027".into()));
    assert!(view.focus == Some(Hit::Open(last.clone())));
    press(&mut view, 28, &data);
    assert!(view.page == last);
    render(&mut view, &data);
    assert!(matches!(&view.targets[4].1,Hit::Copy(_,ip) if ip=="fd00::4"));
    press(&mut view, 1, &data);
    assert!(view.page == network);
    render(&mut view, &data);
    assert!(view.focus == Some(Hit::Open(last)));
    assert_eq!(view.offset, view.max);
    assert!(view.targets.last().unwrap().0.bottom() <= view.viewport.bottom());
    press(&mut view, 1, &data);
    assert!(view.page == Page::List);
}

#[test]
fn disappearing_directory_returns_to_network_and_clears_stale_actions() {
    let mut data = online();
    let network = data.networks[0].id.clone();
    let mut view = View::default();
    view.navigate(Page::Details(network.clone(), Some("792531cba1".into())));
    data.networks[0].devices = None;
    view.refresh(&data);
    render(&mut view, &data);
    assert!(view.page == Page::Details(network, None));
    assert!(view.focus.is_none());
    assert_eq!(view.targets.len(), 4);
    assert!(view.deadline().is_none());
    data.networks[0].devices = Some(vec![]);
    data.networks[0].members_updated_at = Some(1);
    view.refresh(&data);
    render(&mut view, &data);
    assert_eq!(view.targets.len(), 4);
    assert!(view.advance(view.deadline().unwrap()));
}

#[test]
fn disclosure_keeps_keyboard_order_and_refresh_preserves_expansion() {
    let mut data = online();
    let ip = "fd12:3456:789a:bcde:ffff:ffff:ffff:ffff";
    data.networks[0].addresses = vec![ip.into()];
    data.device_id = Some("99408b3329".into());
    let mut view = View {
        animate: Some(false),
        ..View::default()
    };
    let id = data.networks[0].id.clone();
    view.navigate(Page::Details(id.clone(), None));
    render(&mut view, &data);
    let collapsed = view.height(&data);
    press(&mut view, 15, &data);
    for expected in ["Authorized", ip] {
        press(&mut view, 15, &data);
        assert!(matches!(press(&mut view,28,&data), Some(Effect::Copy(value)) if value==expected));
    }
    press(&mut view, 15, &data);
    assert!(view.focus == Some(Hit::Ids));
    press(&mut view, 57, &data);
    assert_eq!(view.height(&data), collapsed + 2 * ServiceCard::ROW);
    view.refresh(&data);
    render(&mut view, &data);
    assert!(view.focus == Some(Hit::Ids));
    for expected in [id.as_str(), "99408b3329"] {
        press(&mut view, 15, &data);
        assert!(matches!(press(&mut view,28,&data),Some(Effect::Copy(value)) if value==expected));
    }
    press(&mut view, 15, &data);
    press(&mut view, 28, &data);
    render(&mut view, &data);
    for _ in 0..3 {
        press(&mut view, 15, &data);
    }
    assert!(matches!(press(&mut view,28,&data),Some(Effect::Copy(value)) if value=="792531cba1"));
    press(&mut view, 1, &data);
    render(&mut view, &data);
    assert!(view.ids.open());
    assert_eq!(view.offset, view.max);
    press(&mut view, 1, &data);
    assert!(!view.ids.open());
}

#[test]
fn disclosure_cancels_stale_clicks_and_collapse_removes_copy_targets() {
    let mut data = online();
    let mut view = View::default();
    view.navigate(Page::Details(data.networks[0].id.clone(), None));
    render(&mut view, &data);
    let (x, y) = view.targets[3].0.center();
    let click = |view: &mut View, pressed: bool| {
        let (x, y) = (x as f64, y as f64);
        view.pointer(
            (x, y),
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                x,
                y,
            },
            &data,
        )
    };
    click(&mut view, true);
    view.refresh(&data);
    render(&mut view, &data);
    click(&mut view, false);
    assert!(!view.ids.open());
    click(&mut view, true);
    click(&mut view, false);
    render(&mut view, &data);
    assert!(view.ids.open());
    assert_eq!(view.targets.len(), 7);
    for _ in 0..4 {
        press(&mut view, 15, &data);
    }
    press(&mut view, 28, &data);
    assert!(view.targets.is_empty());
    render(&mut view, &data);
    assert!(!view.ids.open());
    press(&mut view, 15, &data);
    assert!(matches!(
        view.focus,
        Some(Hit::Open(Page::Details(_, Some(_))))
    ));
    data.networks[0].connected = false;
    view.refresh(&data);
    assert!(view.page == Page::List);
}

#[test]
fn observed_ips_are_copyable_only_without_a_directory() {
    let mut data = online();
    let mut view = View {
        animate: Some(false),
        ..View::default()
    };
    view.navigate(Page::Details(data.networks[0].id.clone(), None));
    data.networks[0].devices = None;
    data.networks[0].neighbors = Some(vec![]);
    let empty = view.height(&data);
    render(&mut view, &data);
    assert_eq!(view.targets.len(), 4);
    data.networks[0].neighbors = Some(vec!["10.42.0.4".into(), "fd00::4".into()]);
    view.refresh(&data);
    render(&mut view, &data);
    assert_eq!(view.height(&data), empty + ServiceCard::ROW);
    assert_eq!(view.targets.len(), 6);
    press(&mut view, 103, &data);
    render(&mut view, &data);
    assert!(view.targets.last().unwrap().0.bottom() <= view.viewport.bottom());
    assert!(matches!(press(&mut view, 28, &data), Some(Effect::Copy(ip)) if ip == "fd00::4"));
    data.networks[0].devices = Some(vec![]);
    view.refresh(&data);
    render(&mut view, &data);
    assert!(view.focus.is_none());
    assert_eq!(view.targets.len(), 4);
    assert_eq!(view.height(&data), empty);
}

#[test]
fn disclosure_tracks_revealed_pixels_and_reverses_without_resizing_the_popup() {
    let data = online();
    let mut view = View {
        animate: Some(false),
        ..View::default()
    };
    view.navigate(Page::Details(data.networks[0].id.clone(), None));
    let full = view.reserved_height(&data);
    let closed = view.height(&data);
    assert_eq!(full - closed, 2 * ServiceCard::ROW);
    render(&mut view, &data);
    let heading = view.targets[3].0;
    let member = view.targets.last().unwrap().0;
    view.ids.toggle(0, 100);
    assert!(view.deadline().is_some());
    assert!(view.advance(50));
    render(&mut view, &data);
    assert_eq!(view.height(&data), closed + ServiceCard::ROW);
    assert_eq!(view.reserved_height(&data), full);
    assert_eq!(view.targets[3].0, heading);
    assert_eq!(
        view.targets.last().unwrap().0,
        member.offset(0, ServiceCard::ROW)
    );
    view.pointer = Some(view.targets[4].0.center());
    assert!(matches!(view.hovered(), Some(Hit::Copy(3, _))));
    view.pointer = Some(view.targets[5].0.center());
    assert!(view.hovered().is_none());

    view.ids.toggle(50, 100);
    render(&mut view, &data);
    assert_eq!(view.height(&data), closed + ServiceCard::ROW);
    assert!(
        !view
            .targets
            .iter()
            .any(|(_, target)| matches!(target, Hit::Copy(3 | 4, _)))
    );
    assert!(view.advance(150));
    render(&mut view, &data);
    assert_eq!(view.height(&data), closed);
    assert_eq!(view.targets.last().unwrap().0, member);
    assert!(view.deadline().is_none());
    assert!(!view.advance(151));
}

#[test]
fn tab_immediately_exposes_a_newly_focused_id() {
    let data = online();
    let mut view = View {
        animate: Some(false),
        ..View::default()
    };
    view.navigate(Page::Details(data.networks[0].id.clone(), None));
    view.focus = Some(Hit::Ids);
    view.ids.toggle(0, 100);
    render(&mut view, &data);
    press(&mut view, 15, &data);
    render(&mut view, &data);
    assert!(matches!(view.focus, Some(Hit::Copy(3, _))));
    assert_eq!(view.height(&data), view.reserved_height(&data));
    assert!(view.deadline().is_none());
}

#[test]
fn tab_to_member_during_collapse_uses_settled_geometry() {
    let mut data = online();
    data.networks[0]
        .devices
        .as_mut()
        .unwrap()
        .resize(10, Device::default());
    let mut view = View {
        animate: Some(false),
        ..View::default()
    };
    view.navigate(Page::Details(data.networks[0].id.clone(), None));
    view.ids.toggle(0, 0);
    view.ids.toggle(1, 100);
    view.advance(51);
    view.focus = Some(Hit::Ids);
    render(&mut view, &data);
    press(&mut view, 15, &data);
    render(&mut view, &data);
    assert!(!view.ids.moving());
    assert!(matches!(view.focus, Some(Hit::Open(_))));
    assert_eq!(view.offset, 0);
    assert!(view.targets[4].0.bottom() <= view.viewport.bottom());
}

#[test]
fn keyboard_copy_can_follow_disclosure_before_the_next_frame() {
    let data = online();
    let mut view = View {
        animate: Some(false),
        ..View::default()
    };
    view.navigate(Page::Details(data.networks[0].id.clone(), None));
    view.focus = Some(Hit::Ids);
    render(&mut view, &data);
    press(&mut view, 28, &data);
    press(&mut view, 15, &data);
    assert!(
        matches!(press(&mut view, 28, &data), Some(Effect::Copy(id)) if id == data.networks[0].id)
    );
}
