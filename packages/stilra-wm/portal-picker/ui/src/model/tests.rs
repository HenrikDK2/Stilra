use super::*;
use crate::data::Catalog;

fn toplevel(handle: u32, app_id: &str, title: &str) -> Toplevel {
    Toplevel {
        handle,
        focus_serial: handle,
        app_id: app_id.into(),
        title: title.into(),
        workspace: 0,
        state: Visibility::Visible,
        output: String::new(),
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        excluded_by: String::new(),
    }
}

#[test]
fn item_count_matches_cards_len_for_any_filter() {
    let context = Context {
        purpose: Purpose::ScreenCast,
        app_id: String::new(),
        types: u32::MAX,
        remember: false,
    };
    let mut model = Model::new(context);
    model.tab = Tab::Windows;

    let mut catalog = Catalog::default();
    catalog.set_toplevel(toplevel(1, "org.Firefox", "Docs"));
    catalog.set_toplevel(toplevel(2, "term", "FIREWALL notes"));
    catalog.set_toplevel(toplevel(3, "editor", "main.rs"));

    for text in ["", "fire", "FIRE", "rs", "zzz"] {
        model.filter = stilra_ui::TextEdit::new(text.into(), 0);

        assert_eq!(
            model.item_count(&catalog),
            model.cards(&catalog).len(),
            "filter {text:?}"
        );
    }
}

#[test]
fn card_order_is_reused_and_tracks_updates_and_filter_changes() {
    let mut model = Model::new(Context {
        purpose: Purpose::ScreenCast,
        app_id: String::new(),
        types: u32::MAX,
        remember: false,
    });
    model.tab = Tab::Windows;
    let mut catalog = Catalog::default();
    for handle in 1..=32 {
        let mut top = toplevel(handle, "Editor", "notes");
        if handle > 1 {
            top.excluded_by = "private".into();
        }
        catalog.set_toplevel(top);
    }
    let before = model.order(&catalog);
    for index in 0..31 {
        assert!(model.item_choice(&catalog, index).is_none());
    }

    assert!(matches!(
        model.item_choice(&catalog, 31),
        Some(Choice::Window(1))
    ));
    assert!(std::rc::Rc::ptr_eq(&before, &model.order(&catalog)));
    catalog.remove_toplevel(1);
    assert_eq!(model.item_count(&catalog), 31);
    catalog.set_toplevel(toplevel(2, "Editor", "draft"));
    model.filter = stilra_ui::TextEdit::new("draft".into(), 0);
    assert_eq!(model.item_count(&catalog), 1);
    assert!(matches!(
        model.item_choice(&catalog, 0),
        Some(Choice::Window(2))
    ));
}
