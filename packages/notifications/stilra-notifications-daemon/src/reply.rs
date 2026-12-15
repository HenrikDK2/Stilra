//! One inline editor and its recipient.
use crate::toast::{Command, Stack};
use stilra_app::text_field;
use stilra_ui::{Rect, Text, TextEdit, interact::PointerHit};
use stilra_wlclient::{KeyEvent, PointerEvent};

const MAX_BYTES: usize = 1024;

#[derive(Default)]
pub struct Reply {
    id: Option<u32>,
    edit: TextEdit,
    visible: bool,
    focused: bool,
}

impl Reply {
    pub fn id(&self) -> Option<u32> {
        self.id
    }

    pub fn open(&mut self, id: u32) {
        self.close();
        self.id = Some(id);
    }

    pub fn close(&mut self) {
        *self = Self::default();
    }

    pub fn field(&self) -> &TextEdit {
        &self.edit
    }

    /// Reconcile against the live layout before exit animations add old cards.
    pub fn layout(&mut self, stack: &Stack) -> bool {
        if let Some(id) = self.id
            && !stack
                .cards
                .iter()
                .any(|card| card.id == id && card.reply.is_some())
        {
            self.close();
            return true;
        }
        false
    }

    /// Wait for a committed, unclipped editor before accepting input.
    pub fn painted(&mut self, stack: &Stack, area: Rect) {
        self.visible = self.id.is_some_and(|id| {
            stack.cards.iter().any(|card| {
                card.id == id
                    && card.alpha > 0
                    && card
                        .reply
                        .is_some_and(|field| !field.is_empty() && field.intersection(area) == field)
            })
        });
    }

    pub fn submit(&mut self, id: u32) -> Option<Command> {
        if !self.visible || self.id != Some(id) || self.edit.value().is_empty() {
            return None;
        }
        let body = self.edit.value().to_owned();
        self.close();
        Some(Command::Reply(id, body))
    }

    pub fn focused(&self) -> bool {
        self.focused
    }

    pub fn advance(&mut self, focused: bool, now: u64) -> (Option<u64>, bool) {
        let focused = focused && self.id.is_some();
        let changed = self.focused != focused;
        self.focused = focused;
        let (deadline, damage) = text_field::advance(&mut self.edit, focused, now);
        (deadline, changed || damage.is_some())
    }

    /// The last painted edit owns selection drags even outside the field.
    pub fn hit(&self, stack: &Stack, x: f64, y: f64) -> PointerHit<usize> {
        if self.edit.pointer_over(x as i32, y as i32) {
            return if self.visible {
                PointerHit::Text
            } else {
                PointerHit::None
            };
        }

        stack.hit(x, y).map_or(PointerHit::None, PointerHit::Action)
    }

    pub fn pointer(&mut self, text: &mut Text, event: PointerEvent) -> bool {
        (self.visible || self.edit.pointer_dragging())
            && text_field::pointer(&mut self.edit, text, event)
    }

    pub fn key(&mut self, mut key: KeyEvent) {
        if !self.visible {
            return;
        }

        // Limit the resulting UTF-8 bytes, including selection replacement.
        let kept = self.edit.value().len() - self.edit.selection().len();
        key.text = key.text.filter(|ch| kept + ch.len_utf8() <= MAX_BYTES);
        text_field::key(&mut self.edit, key);
    }
}

#[cfg(test)]
fn key(sym: u32, text: Option<char>) -> KeyEvent {
    KeyEvent {
        sym,
        text,
        key: 0,
        mods: Default::default(),
        repeated: false,
    }
}

#[test]
fn hidden_reply_requires_reopening_the_visible_recipient() {
    use crate::toast::{Card, MORE_ID};
    let area = Rect::new(0, 0, 320, 140);
    let shown = Stack {
        cards: vec![Card {
            id: 7,
            area,
            content: area,
            title: vec![],
            body: vec![],
            reply: Some(Rect::new(12, 72, 296, 32)),
            progress: None,
            more: None,
            alpha: 255,
            timer: None,
        }],
        ..Stack::default()
    };
    let mut hidden = shown.clone();
    hidden.cards[0].id = MORE_ID;
    hidden.cards[0].reply = None;
    hidden.cards[0].more = Some(1);

    let mut reply = Reply::default();
    reply.open(7);
    reply.layout(&shown);
    reply.painted(&shown, area);
    reply.key(key(0, Some('A')));
    assert_eq!(reply.field().value(), "A");
    reply.layout(&hidden);
    // A fading-out card can survive in the painted stack.
    reply.painted(&shown, area);
    reply.key(key(0, Some('b')));
    assert!(reply.submit(7).is_none());
    assert_eq!(reply.id(), None);
    assert_eq!(reply.field().value(), "");

    reply.open(7);
    reply.layout(&shown);
    reply.key(key(0, Some('c')));
    reply.painted(&shown, Rect::new(0, 0, 320, 50));
    reply.key(key(0, Some('d')));
    assert_eq!(reply.field().value(), "");
    reply.painted(&shown, area);
    reply.key(key(0, Some('e')));
    let mut transparent = shown.clone();
    transparent.cards[0].alpha = 0;
    reply.painted(&transparent, area);
    reply.key(key(stilra_keymap::keysyms::BACKSPACE, None));
    assert!(reply.submit(7).is_none());
    reply.painted(&shown, area);
    assert!(reply.submit(8).is_none());
    assert!(matches!(reply.submit(7), Some(Command::Reply(7, body)) if body == "e"));
}

#[test]
fn shared_editing_respects_the_byte_limit_and_selection() {
    use stilra_keymap::keysyms;
    use stilra_wlclient::KeyMods;

    let mut reply = Reply {
        visible: true,
        id: Some(7),
        edit: TextEdit::new("x".repeat(MAX_BYTES - 1), 0),
        ..Default::default()
    };
    reply.key(key(keysyms::END, None));
    reply.key(key(0, Some('é')));
    assert_eq!(reply.field().value().len(), MAX_BYTES - 1);
    reply.key(KeyEvent {
        mods: KeyMods::SHIFT,
        ..key(keysyms::LEFT, None)
    });
    reply.key(key(0, Some('é')));
    assert_eq!(reply.field().value().len(), MAX_BYTES);
    assert!(reply.field().value().ends_with('é'));
    reply.key(KeyEvent {
        mods: KeyMods::CTRL,
        ..key(u32::from('a'), Some('a'))
    });
    reply.key(key(0, Some('b')));
    reply.key(key(keysyms::HOME, None));
    reply.key(key(0, Some('a')));
    reply.key(key(keysyms::DELETE, None));
    assert!(matches!(reply.submit(7), Some(Command::Reply(7, body)) if body == "a"));
}

#[test]
fn a_painted_editor_and_selection_drag_win_over_default_actions() {
    use crate::toast::Target;
    use stilra_ui::{Scale, Shapes, Theme, Widgets, widgets::NotificationCard};
    use stilra_wlclient::BUTTON_LEFT;

    let area = Rect::new(0, 0, 320, 140);
    let field = Rect::new(12, 72, 296, 32);
    let stack = Stack {
        targets: vec![Target {
            card: 7,
            area,
            command: Command::Invoke(7, "default".into()),
            label: None,
        }],
        ..Default::default()
    };

    let mut text = Text::new("Inter", "monospace");
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let size = area.scaled(scale);
        let mut pixels = vec![0; (size.width * size.height) as usize];
        let mut reply = Reply {
            visible: true,
            id: Some(7),
            edit: TextEdit::new("draft".into(), 0),
            ..Default::default()
        };
        assert!(reply.advance(true, 1).0.is_some());
        Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
            &mut pixels,
            area,
            scale,
            |brush| {
                NotificationCard::new(area, area)
                    .reply_with_focus(field, reply.field(), reply.focused())
                    .paint(brush);
            },
        );
        assert_eq!(reply.hit(&stack, 30., 30.).action(), Some(0));
        assert!(matches!(reply.hit(&stack, 14., 75.), PointerHit::Text));
        let button = |pressed, x, y| PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed,
            x,
            y,
        };
        assert!(reply.pointer(&mut text, button(true, 14., 75.)));
        assert!(reply.pointer(&mut text, PointerEvent::Move { x: 310., y: 30. }));
        assert_eq!(reply.field().selected_text(), "draft");
        assert!(matches!(reply.hit(&stack, 310., 30.), PointerHit::Text));
        assert!(reply.pointer(&mut text, button(false, 310., 30.)));
        assert_eq!(reply.hit(&stack, 310., 30.).action(), Some(0));
        assert_eq!(reply.advance(false, 2), (None, true));
        reply.visible = false;
        assert!(matches!(reply.hit(&stack, 14., 75.), PointerHit::None));
    }
}

#[test]
fn unlabeled_card_actions_have_a_pointer_but_card_gaps_do_not() {
    use crate::toast::Target;
    use stilra_wlclient::cursor_shapes::wp_cursor_shape_device_v1::Shape;

    let reply = Reply::default();
    let mut stack = Stack::default();
    let cursor = |stack: &Stack, y| stilra_app::pointer::shape(reply.hit(stack, 30., y));
    assert!(cursor(&stack, 10.) == Shape::Default);
    for command in [Command::Invoke(7, "default".into()), Command::More] {
        stack.targets = vec![Target {
            card: 7,
            area: Rect::new(0, 0, 320, 32),
            command,
            label: None,
        }];
        assert!(cursor(&stack, 10.) == Shape::Pointer);
        assert!(cursor(&stack, 32.) == Shape::Default);
    }
}
