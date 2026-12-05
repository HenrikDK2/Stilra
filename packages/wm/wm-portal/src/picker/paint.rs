//! Picker dialog painting: frame, header, tabs and footer. Tab bodies and the
//! options column paint in `paint_tabs` and `paint_side`.
use super::{
    data::Catalog,
    hit::Hit,
    images::Images,
    layout::Layout,
    model::{Model, Tab, Zone},
    ui::{
        painter::{Painter, State},
        widgets::{BODY, Kind, SMALL},
    },
};

use stilra_ui::{Rect, text::Style};

const TITLE: Style = Style::new(18, 650);

/// Everything one paint needs besides the painter.
pub struct View<'a> {
    pub model: &'a Model,
    pub catalog: &'a Catalog,
    pub layout: &'a Layout,
    pub images: &'a Images,
    pub hover: Option<Hit>,
}

impl View<'_> {
    pub fn hovered(&self, hit: Hit) -> bool {
        self.hover == Some(hit)
    }
}

pub fn paint(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;

    painter.dialog(layout.dialog);
    header(painter, view);
    tabs(painter, view);

    painter.separator(Rect::new(
        layout.dialog.x,
        layout.tabs[0].bottom() + 4,
        layout.dialog.width,
        1,
    ));

    match view.model.tab {
        Tab::Windows => super::paint_tabs::windows(painter, view),
        Tab::Screens => super::paint_tabs::screens(painter, view),
        Tab::Region => super::paint_tabs::region(painter, view),
    }

    painter.clip(Rect::new(0, 0, i32::MAX / 2, i32::MAX / 2));
    super::paint_side::side(painter, view);
    footer(painter, view);
}

fn header(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let context = &view.model.context;
    let theme = painter.theme;
    let x = layout.icon.right() + 16;

    painter.fill(layout.icon, 12, theme.soft);

    let initial: String = context.app_label().chars().take(1).collect();

    painter.label_centered(&initial, TITLE, layout.icon, theme.accent_text);

    let title = match context.purpose {
        super::model::Purpose::Screenshot => "Choose what to capture".to_owned(),
        super::model::Purpose::Switch => format!("Switch what {} sees", context.app_label()),
        super::model::Purpose::ScreenCast => {
            format!("{} wants to share your screen", context.app_label())
        }
    };

    painter.label(&title, TITLE, x, layout.dialog.y + 18, theme.text1);

    let sentence = "It asked for a screen or a window, and it may remember your choice.";

    let detail = if context.app_id.is_empty() {
        sentence.to_owned()
    } else {
        format!("{} · {sentence}", context.app_id)
    };
    let detail = painter
        .text
        .ellipsize(&detail, SMALL, layout.filter.x - x - 16);

    painter.label(&detail, SMALL, x, layout.dialog.y + 48, theme.text3);

    if view.model.tab == Tab::Windows {
        filter(painter, view);
    }
}

fn filter(painter: &mut Painter<'_>, view: &View<'_>) {
    let rect = view.layout.filter;
    let theme = painter.theme;
    let model = view.model;

    painter.fill(rect, 10, theme.card);
    painter.ring(
        rect,
        10,
        1,
        if model.filtering {
            theme.accent
        } else {
            theme.border
        },
    );

    let (text, ink) = match (model.filter.is_empty(), model.filtering) {
        (true, false) => ("Filter windows  /".to_owned(), theme.text3),
        (true, true) => ("|".to_owned(), theme.text1),
        (false, true) => (format!("{}|", model.filter), theme.text1),
        (false, false) => (model.filter.clone(), theme.text1),
    };

    painter.label(
        &text,
        BODY,
        rect.x + 12,
        rect.y + (rect.height - BODY.line()) / 2,
        ink,
    );
}

fn tabs(painter: &mut Painter<'_>, view: &View<'_>) {
    for (index, tab) in Tab::ALL.into_iter().enumerate() {
        let state = State {
            hover: view.hovered(Hit::Tab(index)),
            selected: view.model.tab == tab,
            disabled: !view.model.context.allows(tab),
            ..State::default()
        };

        painter.tab(view.layout.tabs[index], tab.title(), state);
    }
}

fn footer(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let model = view.model;
    let theme = painter.theme;

    painter.separator(Rect::new(
        layout.footer.x,
        layout.footer.y,
        layout.footer.width,
        1,
    ));

    let mut hints_x = layout.dialog.x + 20;

    if model.context.remember {
        let labels = ["This time", "While app runs", "Until I revoke"];
        let focus =
            (model.zone == Zone::Footer && model.footer == 0).then_some(model.remember as usize);

        painter.segmented(layout.remember, &labels, model.remember as usize, focus);
        hints_x = layout.remember.right() + 20;
    }

    let hints = "Ctrl+1/2/3 tabs   1-9 pick   / filter   Enter share   Esc cancel";
    let hints = painter
        .text
        .ellipsize(hints, SMALL, layout.cancel.x - hints_x - 16);

    painter.label(&hints, SMALL, hints_x, layout.footer.y + 24, theme.text3);

    let footer_focus = |index| model.zone == Zone::Footer && model.footer == index;
    let cancel_state = State {
        hover: view.hovered(Hit::Cancel),
        focus: footer_focus(1),
        ..State::default()
    };

    let primary_state = State {
        hover: view.hovered(Hit::Primary),
        focus: footer_focus(2),
        disabled: !model.can_share(view.catalog),
        ..State::default()
    };

    painter.button(layout.cancel, "Cancel", Kind::Secondary, cancel_state);

    let label = model.primary_label(view.catalog);

    painter.button(layout.primary, &label, Kind::Primary, primary_state);
}
