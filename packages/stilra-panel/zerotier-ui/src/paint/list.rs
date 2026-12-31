use super::{Brush, Health, Hit, I, Page, ROW, Rect, Snapshot, Style, View};
use panel_system::zerotier::Network;
use stilra_ui::{interact::State, widgets::Row};

enum Line<'a> {
    Network(&'a Network),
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
    if online && !data.read_only {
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
    positive: bool,
}

impl View {
    pub(super) fn list(&mut self, brush: &mut Brush, data: &Snapshot) {
        let mut index = 0;
        lines(data, |line| {
            let row = index;
            index += 1;
            let item = match line {
                Line::Caption(label) => return self.caption(brush, row, label),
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
                        positive: active,
                    }
                }
                Line::Join => Item {
                    icon: I::Plus,
                    label: "Join network",
                    note: "",
                    action: Some(Hit::Open(Page::Join)),
                    positive: false,
                },
                Line::Retry => Item {
                    icon: I::Restart,
                    label: if data.health == Health::Offline {
                        "Retry connection"
                    } else {
                        "Refresh status"
                    },
                    note: "",
                    action: Some(Hit::Retry),
                    positive: false,
                },
            };
            self.item(brush, row, item);
        });
    }

    fn item(&mut self, brush: &mut Brush, index: i32, item: Item<'_>) {
        let bounds = self.row(index);
        let arrow = matches!(item.action, Some(Hit::Open(Page::Details(..))));
        let state = item
            .action
            .map_or_else(State::default, |h| self.target(bounds, h));
        if !bounds.intersects(brush.painter.clip()) {
            return;
        }
        let active = item.positive;
        let t = brush.theme;
        let slot = 200 + (index % 24) as usize;
        let (icon, label) = (20, 48);
        let note_end = if arrow { 34 } else { 3 };
        let note_width = brush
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
            .paint(brush, state);
        if !item.note.is_empty() {
            let note_width = 76.max(note_width + 4);
            let value = Rect::new(
                bounds.right() - note_end - note_width,
                bounds.y,
                note_width,
                ROW,
            );
            brush.label_right(
                item.note,
                Style::new(12, 400),
                value,
                if item.positive { t.positive() } else { t.text2 },
            );
        }
    }
}
