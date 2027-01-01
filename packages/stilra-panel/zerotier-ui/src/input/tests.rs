#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use panel_dashboard::drawer::ServiceCard;
use panel_system::zerotier::Device;
use stilra_wlclient::{BUTTON_LEFT, KeyEvent, PointerEvent};

fn online() -> Snapshot {
    Snapshot {
        health: Health::Online,
        visible: true,
        networks: vec![Network {
            id: "8056c2e21c000001".into(),
            name: "Studio".into(),
            connected: true,
            status: "Authorized".into(),
            devices: Some(vec![Device {
                id: "792531cba1".into(),
                name: "Ada".into(),
                ..Device::default()
            }]),
            ..Network::default()
        }],
        ..Snapshot::default()
    }
}

fn press(view: &mut View, key: u32, data: &Snapshot) -> Option<Effect> {
    view.key(
        KeyEvent {
            key,
            sym: 0,
            text: None,
            mods: Default::default(),
            repeated: false,
        },
        data,
    )
}

fn click(view: &mut View, x: f64, pressed: bool, data: &Snapshot) -> Option<Effect> {
    let y = 20.;
    view.pointer(
        (x, y),
        PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed,
            x,
            y,
        },
        data,
    )
}

#[test]
fn join_uses_the_entire_row_and_invalid_input_stays_editable() {
    let mut view = View::default();
    let data = online();
    let rect = Rect::new(0, 0, 284, 36);
    view.viewport = rect;
    view.target(rect, Hit::Open(Page::Join));
    assert!(click(&mut view, 2., true, &data).is_none());
    assert!(click(&mut view, 281., false, &data).is_none());
    view.edit().unwrap().insert('a');
    assert!(press(&mut view, 28, &data).is_none());
    assert!(view.invalid);
    assert_eq!(view.edit().unwrap().value(), "a");
    view.field = Field::plain("8056c2e21c000001");
    let Some(Effect::Command(command)) = press(&mut view, 28, &data) else {
        panic!("missing join")
    };

    let (sender, inbox) = std::sync::mpsc::channel();
    let mut service = crate::Service {
        sender: Some(panel_system::zerotier::Handle::detached(sender)),
        ..Default::default()
    };
    service.submit(&mut view, command);
    assert_eq!(
        inbox.try_recv(),
        Ok(Command::Join("8056c2e21c000001".into()))
    );
    assert!(view.page == Page::List);
    assert!(view.field.is_empty());
}

#[test]
fn release_after_device_removal_or_pointer_leave_is_inert() {
    let mut view = View::default();
    let mut data = online();
    view.viewport = Rect::new(0, 0, 308, 36);
    let net = &data.networks[0];
    let page = Page::Details(net.id.clone(), Some("792531cba1".into()));
    view.target(view.viewport, Hit::Open(page));
    click(&mut view, 100., true, &data);
    view.pointer((0., 0.), PointerEvent::Leave, &data);
    click(&mut view, 100., false, &data);
    assert!(view.page == Page::List);
    click(&mut view, 100., true, &data);
    data.networks[0].devices = None;
    click(&mut view, 100., false, &data);
    assert!(view.page == Page::List);
}

#[test]
fn keyboard_copy_feedback_expires_and_escape_returns_to_the_list() {
    let mut view = View::default();
    let data = online();
    view.navigate(Page::Details(data.networks[0].id.clone(), None));
    let value = data.networks[0].id.clone();
    view.target(Rect::new(100, 50, 128, 28), Hit::Copy(1, value.clone()));
    press(&mut view, 15, &data);
    assert!(matches!(press(&mut view,28,&data),Some(Effect::Copy(actual)) if actual==value));
    view.copied(true);
    assert_eq!(view.notice(), CopyFeedback::Copied);
    assert!(view.advance(view.deadline().unwrap()));
    assert_eq!(view.notice(), CopyFeedback::Idle);
    assert!(press(&mut view, 1, &data).is_none());
    assert!(view.page == Page::List);
    assert!(matches!(press(&mut view, 1, &data), Some(Effect::Close)));
}

#[test]
fn keyboard_reveals_offscreen_actions_without_moving_the_header() {
    let card = ServiceCard(Rect::new(
        0,
        0,
        308,
        ServiceCard::height(2 * ServiceCard::ROW),
    ));
    let mut view = View {
        viewport: card.viewport(),
        max: 108,
        animate: Some(false),
        ..View::default()
    };
    let data = online();
    view.target(card.switch(), Hit::Switch(true));
    view.target(
        ServiceCard::row(
            view.viewport,
            view.viewport.y + 4 * ServiceCard::ROW,
            ServiceCard::ROW,
        ),
        Hit::Open(Page::Join),
    );
    press(&mut view, 15, &data);
    assert_eq!(view.offset, 0);
    press(&mut view, 108, &data);
    assert_eq!(view.offset, 108);
    assert_eq!(view.deadline(), None);
    press(&mut view, 103, &data);
    assert!(matches!(
        press(&mut view, 28, &data),
        Some(Effect::Command(Command::Stop))
    ));
}

#[test]
fn refresh_cancels_stale_copy_and_in_progress_click() {
    let mut view = View::default();
    let mut data = online();
    view.navigate(Page::Details(data.networks[0].id.clone(), None));
    let rect = Rect::new(0, 0, 180, 28);
    view.viewport = rect;
    view.target(rect, Hit::Copy(0, "Authorized".into()));
    press(&mut view, 15, &data);
    let copy = KeyEvent {
        key: 46,
        sym: 0x63,
        text: None,
        mods: stilra_wlclient::KeyMods::CTRL,
        repeated: false,
    };
    assert!(matches!(view.key(copy,&data),Some(Effect::Copy(value)) if value=="Authorized"));
    click(&mut view, 100., true, &data);
    data.networks.clear();
    view.refresh(&data);
    assert!(view.page == Page::List);
    assert!(click(&mut view, 100., false, &data).is_none());
    assert!(view.key(copy, &data).is_none());
}

#[test]
fn only_online_service_claims_an_empty_network_list() {
    let view = View::default();
    let mut data = Snapshot::default();
    assert_eq!(view.height(&data), ServiceCard::height(0));
    data.health = Health::Online;
    assert_eq!(
        view.height(&data),
        ServiceCard::height(2 * ServiceCard::ROW)
    );
    data.networks.push(Network {
        connected: true,
        devices: None,
        ..Network::default()
    });
    assert_eq!(
        view.height(&data),
        ServiceCard::height(2 * ServiceCard::ROW)
    );
}

#[test]
fn vpn_and_zerotier_share_switch_and_first_row_placement() {
    use panel_dashboard::{
        Control,
        details::{Action, Kind, Options, Row},
        drawer::{Card, CardHit},
    };
    use stilra_ui::{Painter, Shapes, Text, Theme};

    let mut vpn = Options {
        control: Some(Control::Vpn),
        ..Default::default()
    };
    for name in ["Studio", "Remote"] {
        vpn.rows.push(Row {
            label: name.into(),
            action: Some(Action::Vpn(name.into())),
            active: name == "Studio",
            kind: Kind::Item,
            icon: None,
            secured: false,
            quiet: false,
            note: "".into(),
        });
    }
    let mut data = online();
    data.networks[0].devices = None;
    let mut view = View::default();
    assert_eq!(view.height(&data), Card::height(&vpn));
    let mut pixels = vec![0; 420 * 200];
    let mut shapes = Shapes::default();
    let mut painter = Painter::new(&mut pixels, (420, 200), 1, &mut shapes);
    let mut text = Text::hermetic();
    for width in [308, 388] {
        let area = Rect::new(10, 12, width, Card::height(&vpn));
        let card = Card::new(area, &vpn, true);
        view.paint(
            &mut painter.widgets(&mut text, &Theme::default()),
            area,
            area,
            &data,
        );
        assert_eq!(view.viewport, card.list_viewport());
        let target = view
            .targets
            .iter()
            .find(|(_, hit)| *hit == Hit::Switch(true))
            .unwrap()
            .0;
        assert_eq!(card.switch(), target);
        assert_eq!(card.hit(&vpn, target.x, target.y), Some(CardHit::Switch));
        assert_eq!(view.targets.len(), 3);
        for (index, row) in card.rows(&vpn) {
            let item = view.targets[index + 1].0;
            assert_eq!((item.x, item.y, item.width), (row.x, row.y, row.width));
            assert_eq!(item.height, 36);
            if index == 0 {
                assert_eq!(item.y - target.bottom(), 12);
            }
            assert_eq!(card.hit(&vpn, item.x, item.y), Some(CardHit::Row(index)));
        }
    }
}

#[test]
fn read_only_refresh_closes_join_but_preserves_network_details() {
    let mut data = online();
    let mut view = View::default();
    view.navigate(Page::Join);
    data.read_only = true;
    view.refresh(&data);
    assert!(view.page == Page::List);
    assert!(!Page::Join.available(&data));
    assert!(Page::Details(data.networks[0].id.clone(), None).available(&data));
}

mod members;
mod rename;

#[test]
fn popup_frost_follows_reveal_and_clears_on_close() {
    use panel_dashboard::drawer::POPOVER_RADIUS;
    use stilra_ui::{Painter, Shapes, Text, Theme};

    let mut view = View::default();
    let data = online();
    let body = Rect::new(8, 3, 388, view.height(&data));
    let partial = Rect::new(4, 17, 194, 58);
    let mut shapes = Shapes::default();
    let mut text = Text::hermetic();
    for visible in [body, partial, Rect::default(), partial, body] {
        let mut pixels = vec![0; 420 * 200];
        shapes.begin_frost(true);
        view.paint(
            &mut Painter::new(&mut pixels, (420, 200), 1, &mut shapes)
                .widgets(&mut text, &Theme::default()),
            body,
            visible,
            &data,
        );
        if visible.is_empty() {
            assert!(shapes.frost_shapes().is_empty());
            assert!(pixels.iter().all(|pixel| *pixel == 0));
        } else {
            assert_eq!(shapes.frost_shapes(), &[(visible, POPOVER_RADIUS)]);
        }
    }
}

mod navigation;
