mod departures;
pub mod notices;
mod pairing;
mod rows;
pub(crate) mod slide;

use crate::{
    dashboard::popup::{Control, Detail},
    render::screen::Screen,
};

use panel_system::bluetooth::{DeviceAction, PairingPrompt};
use std::time::Instant;
use stilra_raster::IconKind;

/// What the open text entry of a detail list is for.
#[derive(Clone, PartialEq)]
pub enum Prompt {
    /// Inline reply to notification `id`.
    Reply(u32),
    /// Password for the Wi-Fi access point at this path.
    Password(String),
    Bluetooth(u32, PairingPrompt),
}

/// What the rail popups paint besides the shared content.
pub struct DetailData<'a> {
    pub desktop: &'a crate::session::desktop::Desktop,
    pub menu: Option<&'a mut crate::rail::app_menu::AppMenu>,
    pub tip: Option<&'a crate::rail::app_tip::Tip>,
    pub previews: Option<&'a crate::rail::previews::Previews>,
    pub calendar: &'a crate::dashboard::calendar::Calendar,
    pub zerotier: &'a mut crate::zerotier::Panel,
    pub live: &'a mut crate::dashboard::live::Capture,
}

#[derive(Clone, PartialEq)]
pub enum Action {
    Output(String),
    Input(String),
    Discovery(bool),
    Bluetooth(String, DeviceAction),
    Network(String),
    Vpn(String),
    Dismiss(u32),
    Reply(u32),
    /// A secured Wi-Fi network without a saved profile: asks for its password.
    Secure(String),
    Notify(u32, String),
    /// Mark every open notification read.
    ClearAll,
}

/// How a detail list row looks and whether the keyboard can select it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Selectable entry: a network, device, output or action.
    Item,
    /// Small heading between groups.
    Section,
    /// Plain information line.
    Text,
    /// A read-only property with a copyable value.
    Property,
    /// Volume of an output, input or application: level in percent and mute state.
    Level(LevelTarget, u8, bool),
    /// Top of a notification entry: image, application and summary. `height` covers the
    /// whole entry card through its body lines and buttons.
    Notice { id: u32, height: i16, has_art: bool },
    /// One wrapped body line of the notification entry above.
    Line,
    /// Mark read button at the top right of the notification entry above.
    Close,
    /// Action button of the entry above: offset from the text column, width, and whether
    /// it starts the button line.
    Button { x: i16, width: i16, first: bool },
    /// Space that closes a notification entry.
    Gap,
}

/// Pulse indices are scoped to their object type.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LevelTarget {
    /// Row of the application list, playing or silent.
    App(u32),
    Input(u32),
    Output,
}

#[derive(Clone, PartialEq)]
pub struct Row {
    pub label: String,
    pub action: Option<Action>,
    /// Connected, default or current: painted with a check mark.
    pub active: bool,
    pub kind: Kind,
    pub icon: Option<IconKind>,
    /// Painted with a lock at the right end.
    pub secured: bool,
    /// An application that does not play now: painted dimmed.
    pub quiet: bool,
    /// Supporting text aligned to the trailing edge.
    pub note: std::borrow::Cow<'static, str>,
}

impl Row {
    pub fn selectable(&self) -> bool {
        self.action.is_some() || matches!(self.kind, Kind::Level(..) | Kind::Property)
    }
}

#[derive(Default)]
pub(crate) enum AudioPage {
    #[default]
    Devices,
    Applications,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum CardFocus {
    #[default]
    None,
    Row,
    Switch,
    AudioTab,
}

#[derive(Default)]
pub struct Options {
    pub(crate) properties: crate::property::Properties,
    pub control: Option<Control>,
    pub refresh_rows: bool,
    pub refresh_art: bool,
    pub rows: Vec<Row>,
    pub selected: usize,
    /// Text entry open in the list, and what it is for.
    pub reply: Option<(
        Prompt,
        stilra_ui::TextEdit<stilra_app::text_field::Credential>,
    )>,
    pub reply_focused: bool,
    pub focus: CardFocus,
    /// Height of the Devices card most recently shown in this Sound popover.
    pub audio_device_height: i32,
    pub(crate) audio: AudioPage,
    next_audio: Option<AudioPage>,
    /// Rows that changed place and still glide to it.
    pub slide: slide::Slide,
    /// First row shown after wheel scrolling; `None` follows the selection.
    pub scroll: Option<usize>,
    pub history: crate::dashboard::drawer::History,
}

impl Options {
    /// The selected row's place in new `rows`: the selection follows its row when the list
    /// reorders, for example after a scan. An unfocused history has no selection to
    /// preserve. Otherwise an arrival while opening can scroll the newest card out of view.
    fn selected_in(&self, control: Option<Control>, rows: &[Row]) -> Option<usize> {
        let old = self.rows.get(self.selected).filter(|_| {
            control != Some(Control::Notifications)
                || self.focus == CardFocus::Row
                || self.reply.is_some()
                || self.scroll.is_some()
        })?;

        rows.iter().position(|row| {
            row.selectable()
                && row.label == old.label
                && row.action == old.action
                && match (row.kind, old.kind) {
                    (Kind::Level(target, ..), Kind::Level(previous, ..)) => target == previous,
                    _ => true,
                }
        })
    }

    /// Whether the application list shows, or will with the next paint.
    pub(crate) fn lists_applications(&self) -> bool {
        let page = self.next_audio.as_ref().unwrap_or(&self.audio);
        self.control == Some(Control::Volume) && matches!(page, AudioPage::Applications)
    }

    pub fn applications(&self) -> bool {
        matches!(self.audio, AudioPage::Applications)
    }

    /// Next selectable row after `from` (or before it when `forward` is false), staying
    /// put at either end.
    pub fn step(&self, from: usize, forward: bool) -> usize {
        let found = if forward {
            (from + 1..self.rows.len()).find(|&index| self.rows[index].selectable())
        } else {
            (0..from).rev().find(|&index| self.rows[index].selectable())
        };

        found.unwrap_or(from)
    }

    /// Each row's identity and top within the list, to tell where rows moved.
    fn keyed_tops(&self) -> Vec<((String, Option<Action>), i32)> {
        crate::dashboard::drawer::row_tops(self)
            .into_iter()
            .zip(&self.rows)
            .map(|(top, row)| ((row.label.clone(), row.action.clone()), top))
            .collect()
    }

    /// The first selectable row, or 0.
    pub fn first_selectable(&self) -> usize {
        self.rows.iter().position(Row::selectable).unwrap_or(0)
    }
}

impl Screen {
    pub fn audio_tab(&mut self, applications: bool) {
        if self.options.applications() != applications {
            self.options.next_audio = Some(if applications {
                AudioPage::Applications
            } else {
                AudioPage::Devices
            });
            self.options.selected = 0;
            self.options.scroll = None;
            self.damage_detail();
        }
    }

    pub fn refresh_details(&mut self, content: &mut crate::Content) {
        let services = &content.services;
        let service_event = std::mem::take(&mut self.options.refresh_rows);
        let art_changed = std::mem::take(&mut self.options.refresh_art);

        let control = match self.detail {
            Some(Detail::Status(control)) => Some(control),
            _ => None,
        };

        let switched = self.options.control != control;

        let next_audio = self.options.next_audio.take();
        let page_changed = next_audio.is_some();

        if !switched
            && next_audio.is_none()
            && (!(service_event || art_changed) || control.is_none())
        {
            return;
        }

        if switched {
            self.options.history = Default::default();
            self.options.reply = None;
            self.options.scroll = None;
            self.options.focus = CardFocus::None;
            self.options.audio = AudioPage::Devices;
            self.options.audio_device_height = 0;
        } else if let Some(page) = next_audio {
            if matches!(page, AudioPage::Applications) {
                self.options.audio_device_height =
                    crate::dashboard::drawer::Card::height(&self.options);
            }

            self.options.audio = page;
        }

        let side = self.scale.physical(notices::APP_ICON_SIZE) as u32;
        let rows = rows::snapshot(
            control,
            services,
            &mut content.text,
            self.options.applications(),
            |app| content.icons.ready(app, side, switched || service_event),
        );
        let pairing = (control == Some(Control::Bluetooth))
            .then(|| self.refresh_pairing(services, &rows))
            .flatten();

        if !switched && rows == self.options.rows {
            if let Some(index) = pairing {
                self.options.selected = index;
            }

            return;
        }

        let kept = self.options.selected_in(control, &rows);

        // Sound devices glide when the default one moves to the top of its list.
        let animate = content.config.dock_motion == crate::config::DockMotion::Animate
            && crate::dashboard::drawer::animated();
        let glide = !switched
            && control == Some(Control::Volume)
            && !self.options.applications()
            && !page_changed;
        // Notification entries slide in and out, and the others glide over the gap.
        let moving_notices = !switched && animate && control == Some(Control::Notifications);
        let old_tops = (glide || moving_notices).then(|| self.options.keyed_tops());
        let (rows, kept) = self.options.with_departures(rows, kept, moving_notices);

        self.options.control = control;
        self.options.rows = rows;
        self.options.properties = Default::default();
        self.options.slide = match old_tops {
            Some(old) => slide::Slide::between(&old, &self.options.keyed_tops(), Instant::now()),
            None => Default::default(),
        };
        self.drawer_input.card_hit = None;
        self.drawer_input.card_pointer = Default::default();
        self.options.selected = pairing.unwrap_or_else(|| match (switched, kept) {
            (false, Some(index)) => index,
            _ => self.options.first_selectable(),
        });

        if kept.is_none()
            && matches!(
                self.options.reply,
                Some((Prompt::Reply(_) | Prompt::Password(_), _))
            )
        {
            self.options.reply = None;
        }

        if control == Some(Control::Notifications) {
            self.options.index_history();
        }
        self.damage_detail();
    }

    pub fn damage_detail(&mut self) {
        if self.drawer.is_some()
            && let Some(rail) = &self.rail
        {
            self.dirty[rail.widgets.len() + 3] = true;
        }
    }

    pub fn choose(&mut self) {
        if matches!(self.options.reply, Some((Prompt::Bluetooth(..), _))) {
            return;
        }

        let Some(row) = self.options.rows.get(self.options.selected) else {
            return;
        };

        if row.kind == Kind::Property {
            self.options.properties.pending = Some(self.options.selected);
            return;
        }

        if let Kind::Level(target, _, muted) = row.kind {
            self.commands
                .push(crate::dashboard::drawer::Command::CardMute(target, !muted));
            return;
        }

        let Some(action) = row.action.clone() else {
            return;
        };

        match action {
            Action::Reply(id) => {
                self.options.reply = Some((
                    Prompt::Reply(id),
                    stilra_app::text_field::Credential::field(4096),
                ));
                self.options.index_history();
            }
            Action::Secure(path) => {
                self.options.reply = Some((
                    Prompt::Password(path),
                    stilra_app::text_field::Credential::field(4096),
                ));
            }
            action => self
                .commands
                .push(crate::dashboard::drawer::Command::Choose(action)),
        }

        self.damage_detail();
    }
}
