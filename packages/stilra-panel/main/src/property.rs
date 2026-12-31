//! Ethernet copies only the value of an explicitly marked read-only property.
use crate::{
    State,
    dashboard::popup::{Control, Detail},
};

impl State {
    pub(crate) fn copy_property(&mut self, output: u32) {
        let Some(screen) = self.screens.get_mut(output) else {
            return;
        };
        if screen.detail == Some(Detail::Status(Control::Ethernet))
            && screen.options.offer_property(|value| {
                self.text_clipboard.as_mut().is_some_and(|clipboard| {
                    clipboard.copy(&self.text_queue, self.seat.serial(), value)
                })
            })
        {
            screen.damage_detail();
        }
    }

    pub(crate) fn property_deadline(&mut self, now: u64) -> Option<u64> {
        let focus = self.seat.keyboard_focus();
        let mut next = None;
        for (output, screen) in self.screens.iter_mut() {
            let status = &mut screen.options.properties.status;
            if status.expire(now) {
                screen.damage_detail();
            } else {
                next = next.into_iter().chain(status.deadline()).min();
            }
            if screen.detail == Some(Detail::ZeroTier) {
                let focused = focus.is_some_and(|key| key.output == output);
                let (deadline, dirty) = screen.zerotier.advance(now, focused);
                if dirty {
                    screen.repaint_zerotier();
                }
                next = next.into_iter().chain(deadline).min();
            }
        }
        next
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
    use super::*;
    use crate::{
        Screen,
        dashboard::details::{self, Kind, Row},
        dashboard::drawer::{Card, CardHit},
        input::keyboard,
    };
    use stilra_ui::{Painter, Rect, Shapes, Text, Theme, widgets::CopyFeedback};
    use stilra_wlclient::{KeyEvent, KeyMods};

    const VALUE: &str = "192.0.2.1, 2001:db8:0:1::1, 2001:db8:0:2::1, 2001:db8:0:3::1";
    fn ethernet() -> Screen {
        let mut screen = Screen::default();
        screen.detail = Some(Detail::Status(Control::Ethernet));
        screen.options.control = Some(Control::Ethernet);
        screen.options.rows.push(Row {
            label: "DNS".into(),
            kind: Kind::Property,
            note: VALUE.into(),
            active: false,
            secured: false,
            quiet: false,
            action: None,
            icon: None,
        });
        screen
    }

    #[test]
    fn only_painted_value_and_glyph_hit_and_stale_geometry_is_inert() {
        let screen = ethernet();
        let options = &screen.options;
        let area = Rect::new(0, 0, 320, 120);
        let card = Card::new(area, options, true);
        let (_, rect) = card.rows(options).next().unwrap();
        let y = rect.center().1;
        let x = rect.right() - 6;
        assert_eq!(card.hit(options, x, y), None);
        let mut pixels = vec![0; 320 * 120];
        let mut shapes = Shapes::default();
        let mut painter = Painter::new(&mut pixels, (320, 120), 1, &mut shapes);
        let mut text = Text::hermetic();
        let theme = Theme::default();
        options.paint_property(&mut painter.widgets(&mut text, &theme), 0, rect, None);
        assert_eq!(card.hit(options, rect.x + 10, y), None);
        assert_eq!(card.hit(options, x, y), Some(CardHit::Row(0)));
        let glyph = options.properties.painted_target(0).unwrap().1.x + 8;
        assert_eq!(card.hit(options, glyph, y), Some(CardHit::Row(0)));
        let moved = Card::new(Rect::new(1, 0, 320, 120), options, true);
        assert_eq!(moved.hit(options, x, y), None);
        assert_eq!(
            card.hit(options, card.switch().center().0, card.switch().center().1),
            Some(CardHit::Switch)
        );
    }

    #[test]
    fn enter_and_keypad_enter_submit_a_password() {
        use stilra_input::keys::{KEY_ENTER, KEY_KEYPAD_ENTER};

        for key in [KEY_ENTER, KEY_KEYPAD_ENTER] {
            let mut screen = ethernet();
            let mut edit = stilra_app::text_field::Credential::field(64);
            edit.insert('x');
            screen.options.reply = Some((details::Prompt::Password("/ap".into()), edit));
            let event = KeyEvent {
                key,
                sym: 0,
                text: Some('\r'),
                mods: KeyMods::NONE,
                repeated: false,
            };
            keyboard::press(&mut screen, event, 0);
            assert!(screen.options.reply.is_none());
            assert!(matches!(
                screen.commands.as_slice(),
                [crate::dashboard::drawer::Command::Connect(path, text)] if path == "/ap" && text == "x"
            ));
        }
    }

    #[test]
    fn keyboard_copies_untruncated_value_only_once_and_reports_failure() {
        let mut screen = ethernet();
        let mut event = KeyEvent {
            key: 28,
            sym: 0,
            text: None,
            mods: KeyMods::NONE,
            repeated: false,
        };
        keyboard::press(&mut screen, event, 0);
        assert_eq!(screen.options.properties.pending, None);
        event.key = 15;
        keyboard::press(&mut screen, event, 0);
        event.key = 46;
        event.mods = KeyMods::CTRL;
        event.sym = 0x63;
        keyboard::press(&mut screen, event, 0);
        assert!(screen.options.offer_property(|text| {
            assert_eq!(text, VALUE);
            false
        }));
        assert_eq!(
            screen.options.properties.status.for_row(0),
            CopyFeedback::Failed
        );
        assert!(
            !screen
                .options
                .offer_property(|_| panic!("duplicate clipboard offer"))
        );
        event.key = 28;
        event.mods = KeyMods::NONE;
        keyboard::press(&mut screen, event, 0);
        assert!(screen.options.offer_property(|text| text == VALUE));
        assert_eq!(
            screen.options.properties.status.feedback(),
            CopyFeedback::Copied
        );
        screen.options.rows[0].kind = Kind::Text;
        assert!(!screen.options.rows[0].selectable());
        screen.choose();
        assert_eq!(screen.options.properties.pending, None);
    }
}
