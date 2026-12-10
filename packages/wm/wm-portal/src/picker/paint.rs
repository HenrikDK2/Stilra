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
    interact::PointerFeedback,
    text::Style,
    widgets::{Button, Modal, Tab as TabButton, TextField},
};

pub struct View<'a> {
    pub model: &'a Model,
    pub catalog: &'a Catalog,
    pub layout: &'a Layout,
    pub images: &'a Images,
    pub hover: Option<Hit>,
    pub feedback: &'a PointerFeedback<Hit>,
    pub now: u64,
    pub keyboard: bool,
}

impl View<'_> {
    pub fn tint(&self, hit: Hit) -> f32 {
        self.feedback.amount(hit, self.now)
    }

    pub fn keyboard_navigation(&self) -> bool {
        self.keyboard && self.model.navigation == Navigation::Keyboard
    }
}

pub fn paint(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    Modal::at(layout.card, 1).paint_card(&mut painter.brush());
    header(painter, view);

    // Cards scroll by pixels: keep partly scrolled rows inside the grid.
    let clip = painter.ui.clip();
    painter
        .ui
        .set_clip(clip.intersection(layout.grid.area().inset(-2)));

    match view.model.tab {
        Tab::Windows => super::paint_tabs::windows(painter, view),
        Tab::Screens => super::paint_tabs::screens(painter, view),
        Tab::Region => super::paint_tabs::region(painter, view),
    }

    painter.ui.set_clip(clip);

    painter.brush().scroll_thumb_feedback(
        layout.scrollbar,
        layout.scroll,
        layout.max_scroll,
        view.tint(Hit::Scrollbar),
    );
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
        .label_left(&title, Modal::TITLE, layout.title, ink);

    for (index, tab) in Tab::ALL.into_iter().enumerate() {
        if let Some(area) = layout.tabs[index] {
            TabButton::new(area, tab.title())
                .style(Style::new(13, 400))
                .paint_feedback(
                    &mut painter.brush(),
                    State {
                        selected: view.model.tab == tab,
                        ..State::default()
                    },
                    Some(view.tint(Hit::Tab(index))),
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

    Button::toolbar_trigger(layout.options, "Options", IconKind::ChevronUp, 0)
        .pointer_tint(view.tint(Hit::Options))
        .paint(
            &mut brush,
            State {
                focus: focus(0),
                selected: model.options_open,
                ..State::default()
            },
        );
    Button::toolbar_caption(layout.cancel, "Cancel")
        .pointer_tint(view.tint(Hit::Cancel))
        .paint(
            &mut brush,
            State {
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
        .pointer_tint(view.tint(Hit::Primary))
        .paint(
            &mut brush,
            State {
                focus: focus(2),
                disabled: !model.can_share(view.catalog),
                ..State::default()
            },
        );
}
