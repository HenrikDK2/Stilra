#![allow(
    clippy::field_reassign_with_default,
    reason = "test fixtures build options incrementally"
)]
use panel_dashboard::{
    Control,
    details::{
        Kind, Options,
        notices::{INSET, LINE, TEXT, TEXT_END},
    },
    drawer::{Card, ServiceCard, card::rows::notice_rect},
};
const ROW: i32 = ServiceCard::ROW;
use crate::dashboard::details::Row;
use std::borrow::Cow;
use stilra_ui::Rect;

fn make_row(kind: Kind) -> Row {
    Row {
        label: String::new(),
        action: None,
        active: false,
        kind,
        icon: None,
        secured: false,
        quiet: false,
        note: Cow::Borrowed(""),
    }
}

#[test]
fn short_card_reveals_selected_row() {
    let mut options = Options::default();
    options.control = Some(Control::Wifi);
    options.rows = vec![make_row(Kind::Item); 10];
    options.selected = 8;
    let card = Card::new(
        Rect::new(0, 0, 360, ServiceCard::height(2 * ROW)),
        &options,
        true,
    );
    assert!(
        card.rows(&options)
            .any(|(i, r)| i == 8 && r.bottom() <= card.list_viewport().bottom())
    );
}

#[test]
fn trust_button_does_not_consume_scroll() {
    let mut options = Options::default();
    options.control = Some(Control::Bluetooth);
    options.rows = vec![make_row(Kind::Item); 10];
    options.rows[1].action = Some(crate::dashboard::details::Action::Bluetooth(
        "a".into(),
        panel_system::bluetooth::DeviceAction::Trust(true),
    ));
    let card = Card::new(
        Rect::new(0, 0, 360, ServiceCard::height(2 * ROW)),
        &options,
        true,
    );
    assert_eq!(card.scrolled(&options, true), 2);
}

#[test]
fn password_reveals_last_scrolled_row() {
    let mut screen = crate::Screen::default();
    screen.options.control = Some(Control::Wifi);
    screen.options.rows = vec![make_row(Kind::Item); 10];

    for selected in [2, 7] {
        screen.options.rows[selected].action =
            Some(crate::dashboard::details::Action::Secure("a".into()));
        screen.options.selected = selected;
        screen.options.scroll = Some(2);
        screen.choose();
        let card = Card::new(
            Rect::new(0, 0, 360, ServiceCard::height(6 * ROW)),
            &screen.options,
            true,
        );
        assert!(
            card.entry(&screen.options)
                .is_some_and(|entry| entry.bottom() <= card.list_viewport().bottom())
        );
        screen.options.reply = None;
    }
}

#[test]
fn volume_card_height_ignores_tab_and_content() {
    let mut devices = Options::default();
    devices.control = Some(Control::Volume);
    let mut apps = Options::default();
    apps.control = Some(Control::Volume);
    apps.audio = crate::dashboard::details::AudioPage::Applications;
    apps.rows = vec![make_row(Kind::Line)];
    let empty = Card::height(&devices);
    assert_eq!(empty, Card::height(&apps));
    apps.rows.clear();
    assert_eq!(empty, Card::height(&apps));
}

#[test]
fn notice_rect_aligns_body_and_buttons_by_has_art() {
    let card = Rect::new(10, 20, 360, 400);
    let left = card.x + INSET;
    let width = card.width - 2 * INSET;

    let line_art = notice_rect(card, Kind::Line, 100, true).unwrap();
    let line_no_art = notice_rect(card, Kind::Line, 100, false).unwrap();
    assert_eq!(
        line_art,
        Rect::new(left + TEXT, 100, width - TEXT - TEXT_END, LINE)
    );
    assert_eq!(
        line_no_art,
        Rect::new(left + INSET, 100, width - INSET - TEXT_END, LINE)
    );

    let button = Kind::Button {
        x: 12,
        width: 80,
        first: true,
    };

    let btn_art = notice_rect(card, button, 120, true).unwrap();
    let btn_no_art = notice_rect(card, button, 120, false).unwrap();
    assert_eq!(btn_art.x, left + TEXT + 12);
    assert_eq!(btn_no_art.x, left + INSET + 12);
}

#[test]
fn card_rows_tracks_has_art_per_notice_entry() {
    let mut options = Options::default();
    options.control = Some(Control::Notifications);
    options.rows = vec![
        make_row(Kind::Notice {
            id: 1,
            height: 120,
            has_art: true,
        }),
        make_row(Kind::Line),
        make_row(Kind::Button {
            x: 0,
            width: 64,
            first: true,
        }),
        make_row(Kind::Gap),
        make_row(Kind::Notice {
            id: 2,
            height: 120,
            has_art: false,
        }),
        make_row(Kind::Line),
        make_row(Kind::Button {
            x: 0,
            width: 64,
            first: true,
        }),
    ];
    options.index_history();
    let rect = Rect::new(0, 0, 360, 400);
    let rects: Vec<Rect> = Card::new(rect, &options, false)
        .rows(&options)
        .map(|(_, r)| r)
        .collect();
    let left = rect.x + INSET;

    assert_eq!(rects[1].x, left + TEXT);
    assert_eq!(rects[2].x, left + TEXT);
    assert_eq!(rects[5].x, left + INSET);
    assert_eq!(rects[6].x, left + INSET);
}

#[test]
fn no_control_outside_a_collapsed_list_viewport() {
    let mut options = Options::default();
    options.control = Some(Control::Wifi);
    options.rows = vec![make_row(Kind::Item)];
    for room in [0, 1, ROW - 1, ROW] {
        let card = Card::new(
            Rect::new(0, 0, 360, ServiceCard::height(room)),
            &options,
            true,
        );
        assert_eq!(card.rows(&options).count(), usize::from(room == ROW));
    }
}
