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
    catalog.toplevels.push(toplevel(1, "org.Firefox", "Docs"));
    catalog
        .toplevels
        .push(toplevel(2, "term", "FIREWALL notes"));
    catalog.toplevels.push(toplevel(3, "editor", "main.rs"));

    for text in ["", "fire", "FIRE", "rs", "zzz"] {
        model.filter = stilra_ui::TextEdit::new(text.into(), 0);

        assert_eq!(
            model.item_count(&catalog),
            model.cards(&catalog).len(),
            "filter {text:?}"
        );
    }
}
