use super::{Brush, Health, Hit, I, Page, ROW, Rect, Snapshot, Style, View};
use panel_system::zerotier::{Device, Network};
use stilra_ui::{
    interact::State,
    widgets::{Row, TreeRow},
};

enum Line<'a> {
    Network(&'a Network),
    Device(&'a Network, &'a Device, bool),
    Caption(&'a str),
    Join,
    Retry,
}

fn lines(data: &Snapshot, mut emit: impl FnMut(Line<'_>)) {
    let online = data.health == Health::Online;
    if online && data.networks.is_empty() && data.error.is_none() {
        emit(Line::Caption("No networks joined"));
    }
    for network in &data.networks {
        emit(Line::Network(network));
        if online
            && network.connected
            && let Some(devices) = &network.devices
        {
            for (index, device) in devices.iter().enumerate() {
                emit(Line::Device(network, device, index + 1 == devices.len()));
            }
        }
    }
    if let Some(error) = data.error.as_deref() {
        emit(Line::Caption(error));
    }
    if data.health == Health::Offline && data.error.is_none() {
        emit(Line::Caption("Check your internet connection."));
    }
    if matches!(data.health, Health::Offline | Health::Unknown) || online && data.error.is_some() {
        emit(Line::Retry);
    }
    if online {
        emit(Line::Join);
    }
}

pub(super) fn count(data: &Snapshot) -> i32 {
    let mut count = 0;
    lines(data, |_| count += 1);
    count
}

struct Item<'a> {
    icon: I,
    label: &'a str,
    note: &'a str,
    action: Option<Hit>,
    child: Option<bool>,
    positive: bool,
}

impl View {
    pub(super) fn list(&mut self, b: &mut Brush, data: &Snapshot) {
        let mut index = 0;
        lines(data, |line| {
            let row = index;
            index += 1;
            let item = match line {
                Line::Caption(label) => return self.caption(b, row, label),
                Line::Network(n) => {
                    let active = n.connected && data.health == Health::Online;
                    Item {
                        icon: I::Ethernet,
                        label: &n.name,
                        note: if active {
                            "Connected"
                        } else if data.health == Health::Online {
                            &n.status
                        } else {
                            "Saved"
                        },
                        action: active.then(|| Hit::Open(Page::Details(n.id.clone(), None))),
                        child: None,
                        positive: active,
                    }
                }
                Line::Device(n, d, last) => Item {
                    icon: if d.phone { I::Phone } else { I::Monitor },
                    label: &d.name,
                    note: device_status(d.online),
                    action: Some(Hit::Open(Page::Details(n.id.clone(), Some(d.id.clone())))),
                    child: Some(last),
                    positive: d.online == Some(true),
                },
                Line::Join => Item {
                    icon: I::Plus,
                    label: "Join network",
                    note: "",
                    action: Some(Hit::Open(Page::Join)),
                    child: None,
                    positive: false,
                },
                Line::Retry => Item {
                    icon: I::Restart,
                    label: "Retry connection",
                    note: "",
                    action: Some(Hit::Retry),
                    child: None,
                    positive: false,
                },
            };
            self.item(b, row, item);
        });
    }

    fn item(&mut self, b: &mut Brush, index: i32, item: Item<'_>) {
        let bounds = self.row(index);
        let arrow = matches!(item.action, Some(Hit::Open(Page::Details(..))));
        let state = item
            .action
            .map_or_else(State::default, |h| self.target(bounds, h));
        if !bounds.intersects(b.painter.clip()) {
            return;
        }
        let active = item.positive && item.child.is_none();
        let t = b.theme;
        let slot = 200 + (index % 24) as usize;
        let center = self.viewport.x + 32;
        let (icon, label) = if let Some(last) = item.child {
            let tree = TreeRow::new(Rect::from_edges(
                center - 42,
                bounds.y,
                bounds.right(),
                bounds.bottom(),
            ));
            let x = tree.branch(b, 0, 0, last).x - bounds.x;
            (x + 12, x + 28)
        } else {
            (20, 48)
        };
        let note_end = if arrow { 34 } else { 3 };
        let note_width = b
            .text
            .measure(item.note, Style::new(12, 400))
            .min((bounds.width - label - note_end - 56).max(0));
        let reserve = if item.note.is_empty() {
            0
        } else {
            note_width + note_end + 6
        };
        Row::choice(bounds, item.label, slot)
            .style(Style::new(14, if active { 500 } else { 400 }))
            .leading_icon(Some(item.icon))
            .leading_insets(icon, label)
            .highlight_active()
            .active(active)
            .trailing_icon(arrow.then_some(I::ChevronRight))
            .reserve_right((reserve - if arrow { 24 } else { 0 }).max(0))
            .paint(b, state);
        if !item.note.is_empty() {
            let note_width = 76.max(note_width + 4);
            let value = Rect::new(
                bounds.right() - note_end - note_width,
                bounds.y,
                note_width,
                ROW,
            );
            b.label_right(
                item.note,
                Style::new(12, 400),
                value,
                if item.positive { t.positive() } else { t.text2 },
            );
        }
    }
}

pub(super) fn device_status(online: Option<bool>) -> &'static str {
    match online {
        Some(true) => "Online",
        Some(false) => "Offline",
        None => "Unknown",
    }
}
