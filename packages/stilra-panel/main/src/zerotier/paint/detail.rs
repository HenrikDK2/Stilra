use super::super::input::Member;
use super::{Brush, Hit, I, Rect, Snapshot, Style, View};
use panel_system::zerotier::{Network, valid_id};
use stilra_ui::widgets::{Button, Disclosure, PropertyRow, TextField};

impl View {
    pub(super) fn properties(
        &mut self,
        brush: &mut Brush,
        data: &Snapshot,
        network: &Network,
        device: Option<Member<'_>>,
    ) {
        if let Some(d) = device {
            self.property(brush, 0, I::Ethernet, "Network", &network.name);
            self.property(brush, 1, I::Monitor, "Device ID", d.id);
            if d.addresses.is_empty() {
                self.caption(brush, 2, "Virtual IP unknown");
            }
            self.virtual_ips(brush, 2, d.addresses);
            return;
        }
        let row = self.row(0);
        let status = PropertyRow::value(row, &network.status, 200)
            .positive(network.connected)
            .value_style(Style::new(13, 500));
        let target = self.copy_value(brush, 0, status);
        brush.label_left(
            "This device",
            Style::new(14, 600),
            Rect::from_edges(row.x + 6, row.y, target.x, row.bottom()),
            brush.theme.text1,
        );
        let ip = address(&network.addresses);
        let value = PropertyRow::new(self.row(1), "My virtual IP", ip, 201)
            .icon(I::Plug)
            .value_style(Style::new(14, 500))
            .ink(brush.theme.text1);
        self.copy_value(brush, 1, value);
        let row = self.row(2);
        let rect = Rect::new(row.x + 4, row.y, row.width - 8, row.height);
        let state = self.target(rect, Hit::Ids);
        Disclosure::new(rect, "Network and device IDs", self.ids.open())
            .open_amount(self.ids.amount())
            .paint(brush, state);
        self.ids_bottom = self.row(5).y;
        if self.ids.open() || self.ids.moving() {
            let clip = brush.painter.clip();
            brush.painter.set_clip(clip.intersection(Rect::from_edges(
                row.x,
                row.bottom(),
                row.right(),
                self.ids_bottom,
            )));
            self.property(brush, 3, I::Ethernet, "Network ID", &network.id);
            self.property(
                brush,
                4,
                I::Monitor,
                "My device ID",
                data.device_id.as_deref().unwrap_or("Unknown"),
            );
            brush.painter.set_clip(clip);
        }
        self.members(brush, network);
    }

    pub(super) fn virtual_ips(&mut self, brush: &mut Brush, start: usize, addresses: &[String]) {
        for (index, ip) in addresses.iter().enumerate() {
            self.property(brush, start + index, I::Plug, "Virtual IP", ip);
        }
    }

    fn property(&mut self, brush: &mut Brush, index: usize, icon: I, label: &str, value: &str) {
        let rect = self.row(index as i32);
        let property = PropertyRow::new(rect, label, value, 200 + index % 24).icon(icon);
        if matches!(index, 3 | 4) && self.ids.moving() && !self.ids.open() {
            property.paint(brush, Default::default());
        } else {
            self.copy_value(brush, index, property);
        }
    }

    fn copy_value(&mut self, brush: &mut Brush, index: usize, property: PropertyRow<'_>) -> Rect {
        let state = self.target(
            property.target(brush.text),
            Hit::Copy(index, property.source().to_owned()),
        );
        property
            .feedback(self.feedback.for_row(index))
            .paint(brush, state)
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

#[test]
fn authorization_ink_uses_state() {
    use panel_system::zerotier::Health;
    use stilra_ui::{Scale, Shapes, Text, Theme, Widgets};
    let theme = Theme::default();
    let mut text = Text::hermetic();
    let mut shapes = Shapes::default();
    for (health, connected, status) in [
        (Health::Online, true, "Autorisiert"),
        (Health::Online, false, "Authorized"),
        (Health::Offline, false, "Authorized"),
    ] {
        let data = Snapshot {
            health,
            networks: vec![Network {
                connected,
                status: status.into(),
                ..Network::default()
            }],
            ..Snapshot::default()
        };
        let mut view = View::default();
        let area = Rect::new(0, 0, 388, 320);
        view.viewport = area;
        let mut pixels = vec![0; 388 * 320];
        Widgets::new(&mut text, &theme, &mut shapes).draw(&mut pixels, area, Scale::ONE, |b| {
            view.properties(b, &data, &data.networks[0], None)
        });
        let row = &pixels[..388 * 36];
        assert_eq!(
            row.contains(&theme.positive().premultiplied_argb()),
            connected,
            "{health:?} {status}"
        );
        if !connected {
            assert!(row.contains(&theme.text2.premultiplied_argb()));
        }
    }
}
