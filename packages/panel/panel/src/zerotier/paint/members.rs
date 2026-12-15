use super::{Brush, Hit, I, Page, ROW, Rect, Style, View};
use panel_system::zerotier::{Device, Network};
use std::time::{SystemTime, UNIX_EPOCH};
use stilra_ui::widgets::Row;
use stilra_wlclient::monotonic_ns;

// Status, virtual IP, disclosure, optional IDs and the section heading.
pub(super) const FIRST: i32 = 6;
pub(super) const NOTE: Style = Style::new(12, 400);

pub(super) fn rows(network: &Network) -> i32 {
    let count = match (&network.peers, &network.devices) {
        (Some(peers), _) => peers.list.len(),
        (None, Some(members)) => members.len(),
        (None, None) => network.neighbors.as_ref().map_or(0, Vec::len),
    };
    FIRST + count.max(1) as i32
}

fn name(device: &Device) -> &str {
    if device.name.is_empty() {
        &device.id
    } else {
        &device.name
    }
}

fn age(seconds: u64) -> String {
    match seconds {
        0..60 => "Updated <1m ago".into(),
        60..3600 => format!("Updated {}m ago", seconds / 60),
        3600..86400 => format!("Updated {}h ago", seconds / 3600),
        _ => format!("Updated {}d ago", seconds / 86400),
    }
}

impl View {
    pub(super) fn restore_member(&mut self, network: &Network) {
        if !std::mem::take(&mut self.restore) {
            return;
        }
        if let Some(Hit::Open(Page::Details(_, Some(id)))) = &self.focus
            && let Some(members) = &network.devices
            && let Some(index) = members.iter().position(|d| d.id == *id)
        {
            self.offset =
                ((FIRST + index as i32 + 1) * ROW - self.hidden_ids() - self.viewport.height)
                    .max(0);
        }
    }

    pub(super) fn group(&self, brush: &mut Brush, index: i32, title: &str, note: &str) {
        let area = self.row(index).inset(6);
        let style = Style::new(14, 600);
        let left = area.x + brush.text.measure(title, style) + 12;
        brush.label_left(title, style, area, brush.theme.text1);
        let mut right = area.right();
        if !note.is_empty() {
            let space = Rect::from_edges(left, area.y, right, area.bottom());
            brush.label_right(note, NOTE, space, brush.theme.text2);
            right -= brush.text.measure(note, NOTE) + 12;
        }
        if right - left >= 12 {
            brush.separator(Rect::new(left, area.center().1, right - left, 1));
        }
    }

    pub(super) fn members(&mut self, brush: &mut Brush, network: &Network) {
        let start = FIRST;
        self.age_deadline = None;
        if let Some(peers) = &network.peers {
            return self.peers(brush, network, peers);
        }
        let Some(members) = network.devices.as_ref() else {
            let addresses = network.neighbors.as_deref();
            let note = if addresses.is_some() {
                "Local cache"
            } else {
                ""
            };
            self.group(brush, start - 1, "Observed addresses", note);
            match addresses {
                None => self.caption(brush, start, "Local network data unavailable."),
                Some([]) => self.caption(brush, start, "No other addresses seen yet."),
                Some(ips) => self.virtual_ips(brush, start as usize, ips),
            }
            return;
        };
        let updated = network.members_updated_at.and_then(|timestamp| {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
            let elapsed = now.checked_sub(timestamp)?;
            let interval = if elapsed < 3600 {
                60
            } else if elapsed < 86400 {
                3600
            } else {
                86400
            };
            self.age_deadline =
                Some(monotonic_ns() + (interval - elapsed % interval) * 1_000_000_000);
            Some(age(elapsed))
        });
        let heading = format!("Other members ({})", members.len());
        self.group(
            brush,
            start - 1,
            &heading,
            updated.as_deref().unwrap_or("Age unknown"),
        );
        if members.is_empty() {
            self.caption(brush, start, "No other members listed.");
        }
        for (index, member) in members.iter().enumerate() {
            let rect = self.row(start + index as i32);
            let page = Page::Details(network.id.clone(), Some(member.id.clone()));
            let state = self.target(rect, Hit::Open(page));
            if !rect.intersects(brush.painter.clip()) {
                continue;
            }
            let ip = member
                .addresses
                .first()
                .map_or("IP unknown", String::as_str);
            let note = Style::new(13, 400);
            let width = brush.text.measure(ip, note).min(rect.width / 2 - 24) + 4;
            Row::choice(rect, name(member), 200 + index % 24)
                .style(Style::new(14, 400))
                .leading_icon(Some(I::Monitor))
                .leading_insets(12, 28)
                .trailing_icon(Some(I::ChevronRight))
                .reserve_right(width + 18)
                .paint(brush, state);
            let value = Rect::new(rect.right() - 32 - width, rect.y, width, rect.height);
            brush.label_right(ip, note, value, brush.theme.text2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_age_distinguishes_minutes_hours_and_days() {
        assert_eq!(age(0), "Updated <1m ago");
        assert_eq!(age(3599), "Updated 59m ago");
        assert_eq!(age(3600), "Updated 1h ago");
        assert_eq!(age(86400), "Updated 1d ago");
    }
}
