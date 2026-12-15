use super::{Brush, Hit, I, Rect, Snapshot, View};
use panel_system::zerotier::{Device, Network, valid_id};
use stilra_ui::widgets::{Button, PropertyRow, TextField};

struct Reading<'a>(I, &'static str, &'a str, bool);

impl View {
    pub(super) fn properties(
        &mut self,
        b: &mut Brush,
        data: &Snapshot,
        network: &Network,
        device: Option<&Device>,
    ) {
        if let Some(d) = device {
            self.property(b, 0, Reading(I::Ethernet, "Network", &network.name, false));
            self.property(b, 1, Reading(I::Monitor, "Device ID", &d.id, false));
            if d.addresses.is_empty() {
                self.caption(b, 2, "Virtual IP unknown");
            }
            for (index, ip) in d.addresses.iter().enumerate() {
                self.property(b, index + 2, Reading(I::Plug, "Virtual IP", ip, false));
            }
            return;
        }
        self.group(b, 0, "My details", "");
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
            self.property(b, index + 1, reading);
        }
        self.members(b, network);
    }

    fn property(
        &mut self,
        b: &mut Brush,
        index: usize,
        Reading(icon, label, value, positive): Reading,
    ) {
        let rect = self.row(index as i32);
        let property = PropertyRow::new(rect, label, value, 200 + index % 24)
            .icon(icon)
            .positive(positive)
            .feedback(self.feedback.for_row(index));
        let state = self.target(property.target(b.text), Hit::Copy(index, value.to_owned()));
        property.paint(b, state);
    }

    pub(super) fn join(&mut self, b: &mut Brush) {
        self.caption(b, 0, "Network ID");
        let field = self.row(1).inset(2);
        let state = self.target(field, Hit::Field);
        TextField::new(field).paint(b, &self.field, state.focus);
        let valid = valid_id(self.field.value().trim());
        let message = if !valid && (self.invalid || !self.field.is_empty()) {
            "Enter all 16 hexadecimal digits."
        } else {
            "Your network may require approval."
        };
        self.caption(b, 2, message);
        let submit = Rect::new(self.viewport.right() - 104, self.row(3).y, 88, 32);
        let cancel = submit.offset(-96, 0);
        Button::new(cancel, "Cancel").paint(b, self.target(cancel, Hit::Cancel));
        let mut state = self.target(submit, Hit::Submit);
        state.disabled = !valid;
        Button::new(submit, "Join").primary().paint(b, state);
    }
}

fn address(values: &[String]) -> &str {
    values.first().map_or("Unknown", String::as_str)
}
