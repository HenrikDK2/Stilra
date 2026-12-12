//! One inline editor and its recipient.
use crate::toast::{Command, Stack};
use stilra_ui::{Rect, TextEdit};

#[derive(Default)]
pub struct Reply {
    id: Option<u32>,
    edit: TextEdit,
    visible: bool,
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
        self.id = None;
        self.visible = false;
        self.edit.clear();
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

    pub fn backspace(&mut self) {
        if self.visible {
            self.edit.backspace();
        }
    }

    pub fn type_text(&mut self, text: Option<char>) {
        if self.visible
            && self.edit.value().len() < 1024
            && let Some(character) = text.filter(|c| !c.is_control())
        {
            self.edit.insert(character);
        }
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
    reply.type_text(Some('A'));
    assert_eq!(reply.field().value(), "A");
    reply.layout(&hidden);
    // A fading-out card can survive in the painted stack.
    reply.painted(&shown, area);
    reply.type_text(Some('b'));
    assert!(reply.submit(7).is_none());
    assert_eq!(reply.id(), None);
    assert_eq!(reply.field().value(), "");

    reply.open(7);
    reply.layout(&shown);
    reply.type_text(Some('c'));
    reply.painted(&shown, Rect::new(0, 0, 320, 50));
    reply.type_text(Some('d'));
    assert_eq!(reply.field().value(), "");
    reply.painted(&shown, area);
    reply.type_text(Some('e'));
    let mut transparent = shown.clone();
    transparent.cards[0].alpha = 0;
    reply.painted(&transparent, area);
    reply.backspace();
    assert!(reply.submit(7).is_none());
    reply.painted(&shown, area);
    assert!(reply.submit(8).is_none());
    assert!(matches!(reply.submit(7), Some(Command::Reply(7, body)) if body == "e"));
}
