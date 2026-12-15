use super::{Brush, Hit, I, Rect, Snapshot, View};
use panel_system::zerotier::{Device, Network, valid_id};
use stilra_ui::widgets::{Button, PropertyRow, TextField};

struct Reading<'a>(I, &'static str, &'a str, bool);

impl View {
    pub(super) fn properties(
        &mut self,
        brush: &mut Brush,
        data: &Snapshot,
        network: &Network,
        device: Option<&Device>,
    ) {
        if let Some(d) = device {
            self.property(
                brush,
                0,
                Reading(I::Ethernet, "Network", &network.name, false),
            );
            self.property(brush, 1, Reading(I::Monitor, "Device ID", &d.id, false));
            if d.addresses.is_empty() {
                self.caption(brush, 2, "Virtual IP unknown");
            }
            self.virtual_ips(brush, 2, &d.addresses);
            return;
        }
        self.group(brush, 0, "My details", "");
        let readings = [
            Reading(
                I::Check,
                "Membership",
                &network.status,
                network.status == "Authorized",
            ),
            Reading(I::Ethernet, "Network ID", &network.id, false),
            Reading(I::Plug, "My virtual IP", address(&network.addresses), false),
            Reading(
                I::Monitor,
                "My device ID",
                data.device_id.as_deref().unwrap_or("Unknown"),
                false,
            ),
        ];
        for (index, reading) in readings.into_iter().enumerate() {
            self.property(brush, index + 1, reading);
        }
        self.members(brush, network);
    }

    pub(super) fn virtual_ips(&mut self, brush: &mut Brush, start: usize, addresses: &[String]) {
        for (index, ip) in addresses.iter().enumerate() {
            self.property(
                brush,
                start + index,
                Reading(I::Plug, "Virtual IP", ip, false),
            );
        }
    }

    fn property(
        &mut self,
        brush: &mut Brush,
        index: usize,
        Reading(icon, label, value, positive): Reading,
    ) {
        let rect = self.row(index as i32);
        let property = PropertyRow::new(rect, label, value, 200 + index % 24)
            .icon(icon)
            .positive(positive)
            .feedback(self.feedback.for_row(index));
        let state = self.target(
            property.target(brush.text),
            Hit::Copy(index, value.to_owned()),
        );
        property.paint(brush, state);
    }

    pub(super) fn join(&mut self, brush: &mut Brush) {
        self.caption(brush, 0, "Network ID");
        let field = self.row(1).inset(2);
        let state = self.target(field, Hit::Field);
        TextField::new(field).paint(brush, &self.field, state.focus);
        let valid = valid_id(self.field.value().trim());
        let message = if !valid && (self.invalid || !self.field.is_empty()) {
            "Enter all 16 hexadecimal digits."
        } else {
            "Your network may require approval."
        };
        self.caption(brush, 2, message);
        let submit = Rect::new(self.viewport.right() - 104, self.row(3).y, 88, 32);
        let cancel = submit.offset(-96, 0);
        Button::new(cancel, "Cancel").paint(brush, self.target(cancel, Hit::Cancel));
        let mut state = self.target(submit, Hit::Submit);
        state.disabled = !valid;
        Button::new(submit, "Join").primary().paint(brush, state);
    }
}

fn address(values: &[String]) -> &str {
    values.first().map_or("Unknown", String::as_str)
}
