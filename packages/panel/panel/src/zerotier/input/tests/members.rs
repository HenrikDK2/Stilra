use super::*;
use stilra_ui::{Scale, Shapes, Text, Theme, Widgets};

fn render(view: &mut View, data: &Snapshot) {
    let area = Rect::new(0, 0, 308, view.height(data).min(260));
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
    assert!(matches!(&view.targets[2].1, Hit::Copy(_,value) if value==&id));
    assert_eq!(view.targets.len(), 45);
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
    assert_eq!(view.targets.len(), 5);
    assert!(view.deadline().is_none());
    data.networks[0].devices = Some(vec![]);
    data.networks[0].members_updated_at = Some(1);
    view.refresh(&data);
    render(&mut view, &data);
    assert_eq!(view.targets.len(), 5);
    assert!(view.advance(view.deadline().unwrap()));
}

#[test]
fn copy_targets_use_network_and_member_ids_from_different_pages() {
    let data = online();
    let mut view = View {
        animate: Some(false),
        ..View::default()
    };
    let id = data.networks[0].id.clone();
    for (device, expected) in [
        (None, id.as_str()),
        (Some("792531cba1".to_string()), "792531cba1"),
    ] {
        view.navigate(Page::Details(id.clone(), device));
        render(&mut view, &data);
        for _ in 0..3 {
            press(&mut view, 15, &data);
        }
        assert!(matches!(press(&mut view,28,&data),Some(Effect::Copy(value)) if value==expected));
    }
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
    assert_eq!(view.targets.len(), 5);
    data.networks[0].neighbors = Some(vec!["10.42.0.4".into(), "fd00::4".into()]);
    view.refresh(&data);
    render(&mut view, &data);
    assert_eq!(view.height(&data), empty + ServiceCard::ROW);
    assert_eq!(view.targets.len(), 7);
    press(&mut view, 103, &data);
    render(&mut view, &data);
    assert!(view.targets.last().unwrap().0.bottom() <= view.viewport.bottom());
    assert!(matches!(press(&mut view, 28, &data), Some(Effect::Copy(ip)) if ip == "fd00::4"));
    data.networks[0].devices = Some(vec![]);
    view.refresh(&data);
    render(&mut view, &data);
    assert!(view.focus.is_none());
    assert_eq!(view.targets.len(), 5);
    assert_eq!(view.height(&data), empty);
}
