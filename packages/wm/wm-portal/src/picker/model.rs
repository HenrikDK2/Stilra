//! Picker state: tab, choice, focus, filter, options. No drawing, no I/O.
use super::data::{Catalog, Toplevel};
use crate::grants::source::{SOURCE_MONITOR, SOURCE_WINDOW, Source, UltrawidePart};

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
}

pub const FRAME_RATES: [Option<u32>; 4] = [None, Some(30), Some(60), Some(120)];
pub const STREAM_SIZES: [&str; 4] = ["Auto", "Native", "Half", "1080p"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub stream_size: usize,
    pub hide_cursor: bool,
    pub frame_rate: usize,
    pub resize: bool,
    pub switchable: bool,
}

/// A window card as the grid shows it.
#[derive(Clone, Copy, Debug)]
pub struct Card<'a> {
    pub toplevel: &'a Toplevel,
    /// Window of the requesting app: last and dashed.
    pub asking: bool,
}

pub struct Model {
    pub context: Context,
    pub tab: Tab,
    pub choice: Option<Choice>,
    pub zone: Zone,
    /// Keyboard focus inside the zone: card, display or setting index.
    pub focus: usize,
    pub filter: stilra_ui::TextEdit,
    pub filtering: bool,
    /// Scroll offset of the window grid in pixels.
    pub scroll: i32,
    /// Remember segment: 0 this time, 1 while running, 2 until revoked.
    pub remember: u32,
    pub settings: Settings,
    /// Footer focus: 0 remember, 1 cancel, 2 primary.
    pub footer: usize,
}

impl Model {
    pub fn new(context: Context) -> Self {
        Self {
            tab: context.first_tab(),
            context,
            choice: None,
            zone: Zone::Grid,
            focus: 0,
            filter: stilra_ui::TextEdit::default(),
            filtering: false,
            scroll: 0,
            remember: 0,
            settings: Settings::default(),
            footer: 2,
        }
    }

    /// Windows in grid order: most recently focused first, the asking app's last.
    pub fn cards<'a>(&self, catalog: &'a Catalog) -> Vec<Card<'a>> {
        let needle = self.filter.value().to_lowercase();
        let mut cards: Vec<Card> = catalog
            .toplevels
            .iter()
            .filter(|toplevel| {
                needle.is_empty()
                    || toplevel.title.to_lowercase().contains(&needle)
                    || toplevel.app_id.to_lowercase().contains(&needle)
            })
            .map(|toplevel| Card {
                toplevel,
                asking: !self.context.app_id.is_empty() && toplevel.app_id == self.context.app_id,
            })
            .collect();

        cards.sort_by_key(|card| (card.asking, std::cmp::Reverse(card.toplevel.focus_serial)));

        cards
    }

    /// Windows hidden by exclude rules (counted only when nothing else lists).
    pub fn excluded_count(&self, catalog: &Catalog) -> usize {
        catalog
            .toplevels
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
                        .toplevels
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
        let choice = match self.tab {
            Tab::Windows => {
                let cards = self.cards(catalog);

                Choice::Window(cards.get(index)?.toplevel.handle)
            }
            Tab::Screens => Choice::Output(catalog.outputs.get(index)?.name.clone()),
            Tab::Region => return None,
        };

        self.selectable(catalog, &choice).then_some(choice)
    }

    /// Items in the current tab's grid zone.
    pub fn item_count(&self, catalog: &Catalog) -> usize {
        match self.tab {
            Tab::Windows => self.cards(catalog).len(),
            Tab::Screens => catalog.outputs.len(),
            Tab::Region => 0,
        }
    }

    pub fn switch_tab(&mut self, tab: Tab) {
        if !self.context.allows(tab) || tab == self.tab {
            return;
        }

        self.tab = tab;
        self.zone = Zone::Grid;
        self.focus = 0;
        self.scroll = 0;
        self.filtering = false;
        self.filter.clear();
    }

    /// Settings the current choice offers, in focus order.
    pub fn visible_settings(&self) -> Vec<Setting> {
        let windows = matches!(self.choice, Some(Choice::Window(_)))
            || (self.choice.is_none() && self.tab == Tab::Windows);
        let mut rows = Vec::new();

        if !windows {
            rows.push(Setting::StreamSize);
        }

        rows.extend([Setting::HideCursor, Setting::FrameRate]);

        if windows {
            rows.push(Setting::OnResize);
        }

        rows.push(Setting::Switchable);

        rows
    }

    pub fn toggle(&mut self, setting: Setting) {
        let settings = &mut self.settings;

        match setting {
            Setting::StreamSize => {
                settings.stream_size = (settings.stream_size + 1) % STREAM_SIZES.len()
            }
            Setting::HideCursor => settings.hide_cursor = !settings.hide_cursor,
            Setting::FrameRate => {
                settings.frame_rate = (settings.frame_rate + 1) % FRAME_RATES.len()
            }
            Setting::OnResize => settings.resize = !settings.resize,
            Setting::Switchable => settings.switchable = !settings.switchable,
        }
    }

    /// Label of the primary button, naming the choice.
    pub fn primary_label(&self, catalog: &Catalog) -> String {
        match &self.choice {
            Some(Choice::Output(name)) => format!("Share {name}"),
            Some(Choice::Ultrawide(_, part)) => format!("Share {}", ultrawide_name(*part)),
            Some(Choice::Window(handle)) => match catalog.toplevel(*handle) {
                Some(toplevel) => format!("Share {}", toplevel.app_id_label()),
                None => "Share".into(),
            },
            Some(Choice::Region(_)) => "Share region".into(),
            None => "Share".into(),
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

impl Toplevel {
    /// Short name for buttons: last app id segment, else the title.
    pub fn app_id_label(&self) -> String {
        let name = self.app_id.rsplit('.').next().unwrap_or("");

        if name.is_empty() {
            self.title.clone()
        } else {
            name.to_owned()
        }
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

impl Model {
    /// Buttons the Windows tab offers when its grid is empty.
    pub fn empty_actions(&self) -> Vec<EmptyAction> {
        let mut actions = Vec::new();

        if !self.filter.is_empty() {
            actions.push(EmptyAction::ClearFilter);
        }

        actions.extend([EmptyAction::ShareScreen, EmptyAction::DrawRegion]);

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
