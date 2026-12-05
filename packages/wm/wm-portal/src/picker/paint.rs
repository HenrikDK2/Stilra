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
        widgets::{BODY, Kind},
    },
};

use stilra_ui::{Rect, text::Style, widgets::Breadcrumb};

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

    layout.card.paint_bordered(&mut painter.brush());
    header(painter, view);
    tabs(painter, view);

    painter.separator(Rect::new(
        layout.dialog.x,
        layout.tabs[0].bottom() + 4,
        layout.dialog.width,
        1,
    ));

    painter.clip(layout.sources);

    match view.model.tab {
        Tab::Windows => super::paint_tabs::windows(painter, view),
        Tab::Screens => super::paint_tabs::screens(painter, view),
        Tab::Region => super::paint_tabs::region(painter, view),
    }

    painter.clip(layout.options);
    super::paint_side::side(painter, view);
    painter.clip(layout.dialog);
    footer(painter, view);
}

fn header(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let context = &view.model.context;
    let theme = painter.theme;
    let x = layout.icon.right() + 12;
    let title_width = layout.filter.right() - x;

    painter.fill(layout.icon, 12, theme.soft);

    let initial: String = context.app_label().chars().take(1).collect();

    painter.label_centered(&initial, TITLE, layout.icon, theme.accent_text);

    let title = match context.purpose {
        super::model::Purpose::Screenshot => "Choose what to capture".to_owned(),
        super::model::Purpose::ScreenCast => {
            format!("{} wants to share your screen", context.app_label())
        }
    };

    let title = painter.text.ellipsize(&title, TITLE, title_width);
    let title_y = layout.icon.y + (layout.icon.height - TITLE.line()) / 2;
    painter.label(&title, TITLE, x, title_y, theme.text1);

    if view.model.tab == Tab::Windows {
        filter(painter, view);
    }
}

fn filter(painter: &mut Painter<'_>, view: &View<'_>) {
    let rect = view.layout.filter;
    let theme = painter.theme;
    let model = view.model;

    let border = if model.filtering {
        theme.accent
    } else {
        theme.border
    };
    Breadcrumb::paint_entry_frame(&mut painter.brush(), rect, 10, Some(border));

    let (text, ink) = match (model.filter.is_empty(), model.filtering) {
        (true, false) => ("Filter windows  /".to_owned(), theme.text3),
        (true, true) => ("|".to_owned(), theme.text1),
        (false, true) => (format!("{}|", model.filter), theme.text1),
        (false, false) => (model.filter.clone(), theme.text1),
    };

    let text = painter.text.ellipsize(&text, BODY, rect.width - 22);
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
    painter.separator(Rect::new(
        layout.footer.x,
        layout.footer.y,
        layout.footer.width,
        1,
    ));

    if model.context.remember {
        let labels = if layout.remember.width >= 275 {
            ["This time", "While app runs", "Until I revoke"]
        } else {
            ["Once", "While open", "Remember"]
        };
        let focus =
            (model.zone == Zone::Footer && model.footer == 0).then_some(model.remember as usize);

        painter.segmented(layout.remember, &labels, model.remember as usize, focus);
    }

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
    let label = painter
        .text
        .ellipsize(&label, BODY, layout.primary.width - 12);

    painter.button(layout.primary, &label, Kind::Primary, primary_state);
}
