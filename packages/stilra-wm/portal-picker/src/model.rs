//! Picker state: tab, choice, focus, filter, options. No drawing, no I/O.
use super::data::{Catalog, Toplevel, Visibility};
use crate::source::{SOURCE_MONITOR, SOURCE_WINDOW, Source, UltrawidePart};
use filter::matches_filter;
use std::rc::Rc;

pub(crate) struct WindowOrder {
    filter: String,
    app_id: String,
    indices: Rc<[usize]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Screens,
    Windows,
    Region,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Screens, Tab::Windows, Tab::Region];

    pub fn title(self) -> &'static str {
        match self {
            Self::Screens => "Screens",
            Self::Windows => "Windows",
            Self::Region => "Region",
        }
    }
}

/// Why the picker is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    ScreenCast,
    Screenshot,
}

/// What the requesting app asked for.
#[derive(Clone, Debug)]
pub struct Context {
    pub purpose: Purpose,
    /// Requesting app id.
    pub app_id: String,
    /// ScreenCast source type mask.
    pub types: u32,
    /// Remember control shown.
    pub remember: bool,
}

impl Context {
    pub fn app_label(&self) -> String {
        let name = self.app_id.rsplit('.').next().unwrap_or("");

        match name.chars().next() {
            Some(first) => first.to_uppercase().chain(name.chars().skip(1)).collect(),
            None => "wm".into(),
        }
    }

    pub fn allows(&self, tab: Tab) -> bool {
        match tab {
            Tab::Screens | Tab::Region => self.types & SOURCE_MONITOR != 0,
            Tab::Windows => self.types & SOURCE_WINDOW != 0,
        }
    }

    pub fn first_tab(&self) -> Tab {
        if self.types & SOURCE_WINDOW != 0 {
            Tab::Windows
        } else {
            Tab::Screens
        }
    }
}

/// One selectable source; a single selection spans every tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Window(u32),
    Output(String),
    Ultrawide(String, UltrawidePart),
    Region(Source),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Grid,
    Options,
    Footer,
}

/// Rows of the options column, in tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    StreamSize,
    HideCursor,
    FrameRate,
    OnResize,
    Switchable,
    Remember,
}

pub const FRAME_RATES: [Option<u32>; 4] = [None, Some(30), Some(60), Some(120)];
pub const STREAM_SIZES: [&str; 4] = ["Auto", "Native", "Half", "1080p"];

pub use super::settings::Settings;

/// A window card as the grid shows it.
#[derive(Clone, Copy, Debug)]
pub struct Card<'a> {
    pub toplevel: &'a Toplevel,
    pub asking: bool,
}

pub struct Model {
    pub context: Context,
    pub tab: Tab,
    pub choice: Option<Choice>,
    pub zone: Zone,
    pub navigation: super::ui::input::Navigation,
    /// Keyboard focus inside the source grid.
    pub focus: usize,
    pub filter: stilra_ui::TextEdit,
    pub filtering: bool,
    /// Painted pixel offset of the grid; any write outside the animator is adopted as a jump.
    pub scroll: i32,
    pub scrolling: stilra_app::ScrollDriver,
    /// The session allows scroll animation.
    pub glide: super::settings::Glide,
    pub scrollbar_drag: Option<stilra_ui::scroll::thumb::Drag>,
    pub options_open: bool,
    pub option_focus: usize,
    pub dropdown: Option<usize>,
    pub dropdown_focus: usize,
    /// Remember segment: 0 this time, 1 while running, 2 until revoked.
    pub remember: u32,
    pub settings: Settings,
    /// Footer focus: 0 Options, 1 Cancel, 2 Share.
    pub footer: usize,
}

impl Model {
    pub fn new(context: Context) -> Self {
        Self {
            tab: context.first_tab(),
            context,
            choice: None,
            zone: Zone::Grid,
            navigation: super::ui::input::Navigation::Pointer,
            focus: 0,
            filter: stilra_ui::TextEdit::default(),
            filtering: false,
            scroll: 0,
            scrolling: stilra_app::ScrollDriver::default(),
            glide: super::settings::Glide::session(),
            scrollbar_drag: None,
            options_open: false,
            option_focus: 0,
            dropdown: None,
            dropdown_focus: 0,
            remember: 0,
            settings: Settings::default(),
            footer: 2,
        }
    }

    /// Protocol updates invalidate the catalog's index. Each read also checks the
    /// filter and requesting app, including edits made outside key handling.
    fn order(&self, catalog: &Catalog) -> Rc<[usize]> {
        let mut order = catalog.order.borrow_mut();
        let filter = self.filter.value();
        let app_id = &self.context.app_id;
        if let Some(previous) = order.as_ref()
            && previous.filter == filter
            && previous.app_id == *app_id
        {
            return previous.indices.clone();
        }
        let needle = filter.to_lowercase();
        let mut indices: Vec<_> = catalog
            .toplevels()
            .iter()
            .enumerate()
            .filter_map(|(i, t)| matches_filter(t, &needle).then_some(i))
            .collect();
        indices.sort_unstable_by_key(|&i| {
            let top = &catalog.toplevels()[i];
            (
                top.state == Visibility::OtherWorkspace,
                !app_id.is_empty() && top.app_id == *app_id,
                std::cmp::Reverse(top.focus_serial),
                i,
            )
        });
        let indices: Rc<[usize]> = indices.into();
        *order = Some(WindowOrder {
            filter: filter.into(),
            app_id: app_id.clone(),
            indices: indices.clone(),
        });
        indices
    }

    pub fn cards<'a>(&self, catalog: &'a Catalog) -> Vec<Card<'a>> {
        self.order(catalog)
            .iter()
            .map(|&i| {
                let toplevel = &catalog.toplevels()[i];
                Card {
                    toplevel,
                    asking: !self.context.app_id.is_empty()
                        && toplevel.app_id == self.context.app_id,
                }
            })
            .collect()
    }

    /// Windows hidden by exclude rules (counted only when nothing else lists).
    pub fn excluded_count(&self, catalog: &Catalog) -> usize {
        catalog
            .toplevels()
            .iter()
            .filter(|toplevel| toplevel.excluded())
            .count()
    }

    pub fn selectable(&self, catalog: &Catalog, choice: &Choice) -> bool {
        match choice {
            Choice::Window(handle) => catalog
                .toplevel(*handle)
                .is_some_and(|toplevel| !toplevel.excluded()),
            Choice::Output(name) => catalog.output(name).is_some(),
            Choice::Region(Source::Region { output, rect, pin }) => {
                catalog.output(output).is_some_and(|output| {
                    rect.x >= 0
                        && rect.y >= 0
                        && rect.width.saturating_add(rect.x as u32) <= output.mode.width
                        && rect.height.saturating_add(rect.y as u32) <= output.mode.height
                }) && pin.as_ref().is_none_or(|app_id| {
                    catalog
                        .toplevels()
                        .iter()
                        .any(|top| &top.app_id == app_id && !top.excluded())
                })
            }
            Choice::Region(_) => false,
            Choice::Ultrawide(name, _) => catalog.output(name).is_some_and(|o| o.mode.ultrawide()),
        }
    }

    pub fn can_share(&self, catalog: &Catalog) -> bool {
        self.choice
            .as_ref()
            .is_some_and(|choice| self.selectable(catalog, choice))
    }

    /// Choice of the card or display at `index` in the current tab, if selectable.
    pub fn item_choice(&self, catalog: &Catalog, index: usize) -> Option<Choice> {
        match self.tab {
            Tab::Windows => {
                let top = &catalog.toplevels()[*self.order(catalog).get(index)?];
                (!top.excluded()).then_some(Choice::Window(top.handle))
            }
            Tab::Screens => Some(Choice::Output(catalog.outputs.get(index)?.name.clone())),
            Tab::Region => None,
        }
    }

    /// Items in the current tab's grid zone.
    pub fn item_count(&self, catalog: &Catalog) -> usize {
        if self.tab == Tab::Windows && !self.filter.is_empty() {
            self.order(catalog).len()
        } else {
            self.source_count(catalog)
        }
    }

    pub fn source_count(&self, catalog: &Catalog) -> usize {
        match self.tab {
            Tab::Windows => catalog.toplevels().len(),
            Tab::Screens => catalog.outputs.len(),
            Tab::Region => 0,
        }
    }

    pub fn has_filter(&self, catalog: &Catalog) -> bool {
        catalog.toplevels().len() >= 7 || !self.filter.is_empty()
    }

    pub fn first_source(&mut self, catalog: &Catalog) {
        self.focus = 0;
        self.scroll = 0;
        self.choice = match self.tab {
            Tab::Windows => self
                .cards(catalog)
                .iter()
                .enumerate()
                .find(|(_, card)| !card.toplevel.excluded())
                .map(|(index, card)| {
                    self.focus = index;
                    Choice::Window(card.toplevel.handle)
                }),
            _ => self.item_choice(catalog, 0),
        };
    }

    pub fn switch_tab(&mut self, tab: Tab, catalog: &Catalog) {
        if !self.context.allows(tab) || tab == self.tab {
            return;
        }

        self.tab = tab;
        self.zone = Zone::Grid;
        self.filtering = false;
        self.filter.clear();
        self.close_options();
        self.first_source(catalog);
    }

    pub fn close_options(&mut self) {
        self.options_open = false;
        self.dropdown = None;
        self.option_focus = 0;

        if self.zone == Zone::Options {
            self.zone = Zone::Footer;
        }
    }
}

pub fn ultrawide_name(part: UltrawidePart) -> &'static str {
    match part {
        UltrawidePart::Center => "16:9 center",
        UltrawidePart::Left => "Left half",
        UltrawidePart::Right => "Right half",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmptyAction {
    ClearFilter,
    ShareScreen,
    DrawRegion,
}

impl EmptyAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::ClearFilter => "Clear filter",
            Self::ShareScreen => "Share a screen",
            Self::DrawRegion => "Draw a region",
        }
    }
}

mod filter;

#[cfg(test)]
mod tests;

impl Model {
    /// Buttons the Windows tab offers when its grid is empty.
    pub fn empty_actions(&self) -> Vec<EmptyAction> {
        let mut actions = Vec::new();

        if !self.filter.is_empty() {
            actions.push(EmptyAction::ClearFilter);
        }

        if self.context.allows(Tab::Screens) {
            actions.extend([EmptyAction::ShareScreen, EmptyAction::DrawRegion]);
        }

        actions
    }

    /// Text of the empty Windows grid.
    pub fn empty_message(&self, catalog: &Catalog) -> String {
        if !self.filter.is_empty() {
            return format!("No windows match \u{201c}{}\u{201d}", self.filter.value());
        }

        match self.excluded_count(catalog) {
            0 => "No windows open: share a screen or region instead".into(),
            hidden => format!(
                "No windows open: share a screen or region instead. \
                 {hidden} windows are hidden by rules"
            ),
        }
    }
}
