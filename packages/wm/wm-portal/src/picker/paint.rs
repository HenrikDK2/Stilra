//! Picker frame, title, source controls and fixed actions.
use super::{
    data::Catalog,
    hit::Hit,
    images::Images,
    layout::Layout,
    model::{Model, Purpose, Tab, Zone},
    ui::{
        input::Navigation,
        painter::{Painter, State},
    },
};

use stilra_ui::{
    IconKind,
    text::Style,
    widgets::{Button, Tab as TabButton, TextField},
};

pub struct View<'a> {
    pub model: &'a Model,
    pub catalog: &'a Catalog,
    pub layout: &'a Layout,
    pub images: &'a Images,
    pub hover: Option<Hit>,
    pub keyboard: bool,
}

impl View<'_> {
    pub fn hovered(&self, hit: Hit) -> bool {
        self.hover == Some(hit)
    }

    pub fn keyboard_navigation(&self) -> bool {
        self.keyboard && self.model.navigation == Navigation::Keyboard
    }
}

pub fn paint(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    layout.card.paint_bordered(&mut painter.brush());
    header(painter, view);

    match view.model.tab {
        Tab::Windows => super::paint_tabs::windows(painter, view),
        Tab::Screens => super::paint_tabs::screens(painter, view),
        Tab::Region => super::paint_tabs::region(painter, view),
    }

    painter
        .brush()
        .scroll_thumb(layout.scrollbar, layout.scroll, layout.max_scroll);
    footer(painter, view);

    if view.model.options_open {
        super::paint_side::paint(painter, view);
    } else {
        super::paint_tabs::metadata(painter, view);
    }
}

fn header(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let context = &view.model.context;

    let title = match context.purpose {
        Purpose::Screenshot => "Choose what to capture".to_owned(),
        Purpose::ScreenCast => format!("Share with {}", context.app_label()),
    };

    let ink = painter.theme.text1;
    painter
        .brush()
        .label_left(&title, Style::new(24, 400), layout.title, ink);

    for (index, tab) in Tab::ALL.into_iter().enumerate() {
        if let Some(area) = layout.tabs[index] {
            TabButton::new(area, tab.title())
                .style(Style::new(13, 400))
                .paint(
                    &mut painter.brush(),
                    State {
                        hover: view.hovered(Hit::Tab(index)),
                        selected: view.model.tab == tab,
                        ..State::default()
                    },
                );
        }
    }

    if let Some(area) = layout.filter {
        TextField::new(area)
            .rounded(8, 12)
            .style(Style::new(13, 400))
            .placeholder("Filter windows")
            .paint(
                &mut painter.brush(),
                &view.model.filter,
                view.model.filtering && view.keyboard,
            );
    }
}

fn footer(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let model = view.model;
    let focus =
        |index| view.keyboard_navigation() && model.zone == Zone::Footer && model.footer == index;

    let mut brush = painter.brush();

    Button::toolbar_trigger(layout.options, "Options", IconKind::ChevronUp, 0).paint(
        &mut brush,
        State {
            hover: view.hovered(Hit::Options),
            focus: focus(0),
            selected: model.options_open,
            ..State::default()
        },
    );
    Button::toolbar_caption(layout.cancel, "Cancel").paint(
        &mut brush,
        State {
            hover: view.hovered(Hit::Cancel),
            focus: focus(1),
            ..State::default()
        },
    );

    let label = if model.context.purpose == Purpose::Screenshot {
        "Capture"
    } else {
        "Share"
    };
    Button::toolbar_caption(layout.primary, label)
        .primary()
        .paint(
            &mut brush,
            State {
                hover: view.hovered(Hit::Primary),
                focus: focus(2),
                disabled: !model.can_share(view.catalog),
                ..State::default()
            },
        );
}
