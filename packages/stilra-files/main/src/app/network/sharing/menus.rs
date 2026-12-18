//! Row menus. Every action for a person or device lives here, so the list
//! itself carries no buttons.
use super::{Access, Availability, Opened, Sharing};
use files_ops::devices::sharing::Device;
use stilra_app::ui::{IconKind, widgets::PopupItem};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Available(Availability),
    Access(Access),
    Allow(Device),
    Block(Device),
    Devices,
    Renew,
    Remove,
    Unblock,
    Unpin(Device),
    Unban(Device),
    Private(bool),
    None,
}

pub(super) struct Item {
    pub label: String,
    pub checked: bool,
    pub section: bool,
    pub tone: Tone,
    pub choice: Choice,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Plain,
    Destructive,
    Heading,
}

impl Item {
    fn new(label: impl Into<String>, choice: Choice) -> Self {
        Self {
            label: label.into(),
            checked: false,
            section: false,
            tone: Tone::Plain,
            choice,
        }
    }
    fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }
    fn section(mut self) -> Self {
        self.section = true;
        self
    }
    fn destructive(mut self) -> Self {
        self.tone = Tone::Destructive;
        self
    }

    pub(super) fn popup(&self) -> PopupItem<'_> {
        let mut item = if self.tone == Tone::Heading {
            PopupItem::heading(&self.label)
        } else {
            PopupItem::new(&self.label)
        };
        if self.checked {
            item = item.symbol(IconKind::Check);
        }
        if self.section {
            item = item.section();
        }
        if self.tone == Tone::Destructive {
            item = item.destructive();
        }
        item
    }
}

pub(super) fn when(zone: &stilra_time::TimeZone, at: u64) -> String {
    let today = stilra_time::LocalTime::now_in(zone).date;
    zone.local_time(at as i64).compact(today)
}

/// A last sighting: Now, Today, a weekday within the week, else a date.
pub(super) fn seen(zone: &stilra_time::TimeZone, at: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    seen_at(zone, at, now)
}

pub(super) fn seen_at(zone: &stilra_time::TimeZone, at: u64, now: u64) -> String {
    if at == 0 {
        return String::new();
    }
    let date = zone.local_time(at as i64).date;
    let today = zone.local_time(now as i64).date;
    match now.saturating_sub(at) {
        // Sightings move in one-minute steps.
        0..180 => "Now".into(),
        _ if date == today => "Today".into(),
        age if age < 6 * 86_400 => date.weekday_name().into(),
        _ => date.day_month_year(),
    }
}

impl Sharing {
    pub(super) fn items(&self, kind: &Opened) -> Vec<Item> {
        match kind {
            Opened::Available => self.available_items(),
            Opened::Person(account) => self.person_items(account),
            Opened::Device(_, device, true) => vec![
                Item::new("Allow", Choice::Allow(*device)),
                Item::new("Block", Choice::Block(*device)),
            ],
            Opened::Device(_, device, false) => vec![
                Item::new("Allowed", Choice::None).checked(true),
                Item::new("Blocked", Choice::Block(*device)),
                Item::new("Remove device", Choice::Unpin(*device))
                    .section()
                    .destructive(),
            ],
            Opened::Banned(device) => vec![Item::new("Unblock", Choice::Unban(*device))],
            Opened::Here => {
                let private = self.here.as_ref().is_some_and(|h| self.trusted(&h.network));
                vec![
                    Item::new("Private", Choice::Private(true)).checked(private),
                    Item::new("Public", Choice::Private(false)).checked(!private),
                ]
            }
        }
    }

    fn available_items(&self) -> Vec<Item> {
        let current = self.availability();
        let mut options = vec![Availability::Private];
        if let Some(status) = &self.status {
            options.extend(
                status
                    .people
                    .trusted
                    .iter()
                    .map(|t| Availability::Only(t.network.clone())),
            );
        }
        if let Some(here) = &self.here
            && !self.trusted(&here.network)
        {
            options.push(Availability::Only(here.network.clone()));
        }
        for network in self.zerotier().into_iter().filter_map(|p| p.network) {
            let only = Availability::Only(network);
            // perf-ok: small bounded list; a set would cost more
            if !options.contains(&only) {
                options.push(only);
            }
        }
        if let Availability::Only(network) = &current
            && !options.contains(&current)
        {
            options.push(Availability::Only(network.clone()));
        }
        options.push(Availability::All);
        let last = options.len() - 1;
        options
            .into_iter()
            .enumerate()
            .map(|(index, option)| {
                let item = Item::new(self.available_label(&option), Choice::None)
                    .checked(option == current);
                let item = Item {
                    choice: Choice::Available(option),
                    ..item
                };
                if index == last { item.section() } else { item }
            })
            .collect()
    }

    fn person_items(&self, account: &str) -> Vec<Item> {
        if self.person(account).is_some_and(|p| p.disabled) {
            return vec![
                Item::new("Unblock", Choice::Unblock),
                Item::new("Remove access", Choice::Remove)
                    .section()
                    .destructive(),
            ];
        }
        let access = self
            .members()
            .into_iter()
            .find(|(a, _)| a == account)
            .map_or(Access::ReadOnly, |(_, access)| access);
        let mut items = vec![
            Item::new("Can view", Choice::Access(Access::ReadOnly))
                .checked(access == Access::ReadOnly),
            Item::new("Can edit", Choice::Access(Access::ReadWrite))
                .checked(access == Access::ReadWrite),
        ];
        // Each waiting device is answered on its own: never in one batch.
        for device in self.waiting(account) {
            let label = format!("New device: {}", self.device_label(device));
            items.push(Item {
                tone: Tone::Heading,
                ..Item::new(label, Choice::None).section()
            });
            items.push(Item::new("Allow", Choice::Allow(device)));
            items.push(Item::new("Block", Choice::Block(device)));
        }
        if self.shared() {
            items.push(Item::new("Devices", Choice::Devices).section());
            items.push(Item::new("New password", Choice::Renew));
        }
        let remove = Item::new("Remove access", Choice::Remove).destructive();
        items.push(if self.shared() {
            remove
        } else {
            remove.section()
        });
        items
    }
}
