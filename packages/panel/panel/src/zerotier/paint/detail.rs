use super::{Brush, Hit, I, Rect, Snapshot, View, list::device_status};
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
        let readings = if let Some(d) = device {
            [
                Reading(I::Ethernet, "Network", &network.name, false),
                Reading(
                    I::Activity,
                    "Device status",
                    device_status(d.online),
                    d.online == Some(true),
                ),
                firewall("Device firewall", d.firewall),
                Reading(I::Plug, "Address", address(&d.addresses), false),
                Reading(
                    if d.phone { I::Phone } else { I::Monitor },
                    "Device ID",
                    &d.id,
                    false,
                ),
            ]
        } else {
            [
                Reading(
                    I::Check,
                    "Membership",
                    &network.status,
                    network.status == "Authorized",
                ),
                Reading(I::Ethernet, "Network ID", &network.id, false),
                firewall("Local firewall", data.firewall),
                Reading(I::Plug, "My address", address(&network.addresses), false),
                Reading(
                    I::Monitor,
                    "My device ID",
                    data.device_id.as_deref().unwrap_or("Unknown"),
                    false,
                ),
            ]
        };
        for (index, Reading(icon, label, value, positive)) in readings.into_iter().enumerate() {
            let rect = self
                .row(index as i32)
                .offset(0, if index < 2 { 0 } else { 8 });
            if index == 2 {
                b.separator(Rect::new(rect.x, rect.y - 4, rect.width, 1));
            }
            let property = PropertyRow::new(rect, label, value, 200 + index)
                .icon(icon)
                .positive(positive)
                .feedback(self.feedback.for_row(index));
            let hit = Hit::Copy(index, value.to_owned());
            let state = self.target(property.target(b.text), hit);
            property.paint(b, state);
        }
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

fn firewall(label: &'static str, active: Option<bool>) -> Reading<'static> {
    let value = match active {
        Some(true) => "Active",
        Some(false) => "Inactive",
        None => "Unknown",
    };
    Reading(I::Vpn, label, value, active == Some(true))
}

fn address(values: &[String]) -> &str {
    values.first().map_or("Unknown", String::as_str)
}
