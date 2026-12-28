//! Card pixels painted once at their canonical origin and copied while the card only moves
//! or fades, so an animation frame costs a copy per card instead of a repaint. At integer
//! scales and whole-pixel positions copies match a full repaint pixel-for-pixel; at fractional
//! scales cards glide rigidly without internal 1px jitter and repaint afresh once settled.
//! Cards holding a live reply field still repaint; card overlaps are repainted over the copies.

use crate::{
    frame::Inputs,
    motion::fade_rect,
    overlaps::Overlaps,
    toast::{Card, Command, Stack},
};
use stilra_ui::{Rect, Scale, Shapes, Text, Theme, interact::State, widgets::Widgets};

/// Everything a card's pixels depend on besides its position and fade.
#[derive(PartialEq)]
struct Key<'a> {
    /// The card moved to the origin, opaque.
    card: Card,
    item: Option<Item<'a>>,
    actions: Vec<Action>,
}

mod item;
mod render;
use item::{Item, item_key};
pub(crate) use render::sprite_rect;
use render::{Sprite, blit, render};

#[derive(PartialEq)]
enum ActionKind {
    More,
    Dismiss,
    Choice,
}

#[derive(PartialEq)]
struct Action {
    area: Rect,
    label: String,
    kind: ActionKind,
    state: State,
    tint: u32,
}

/// Shared paint state for the cached and newly rendered cards in one stack.
pub(crate) struct CardPaint<'a> {
    pub(crate) text: &'a mut Text,
    pub(crate) theme: &'a Theme,
    pub(crate) shapes: &'a mut Shapes,
    pub(crate) stack: &'a Stack,
    pub(crate) scale: Scale,
    pub(crate) inputs: &'a Inputs<'a>,
}

/// Painted cards of one surface. Keep them only while cards animate.
#[derive(Default)]
pub struct Sprites {
    sprites: Vec<Sprite>,
    setting: Option<(Theme, Scale, bool)>,
    overlaps: Overlaps,
    /// Stride, length and physical areas of the last frame painted here: the rest of
    /// that surface was left clear.
    drawn: Option<(usize, usize, Vec<Rect>)>,
}

impl Sprites {
    pub fn is_empty(&self) -> bool {
        self.sprites.is_empty() && self.drawn.is_none() && self.setting.is_none()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Clear `pixels` and paint the stack's cards from their sprites, fading those that
    /// fade, and repaint only where cards overlap; false, with nothing touched, when a copy
    /// cannot be used (e.g. a live reply field).
    pub fn paint(
        &mut self,
        mut paint: CardPaint<'_>,
        pixels: &mut [u32],
        area: Rect,
        stride: usize,
    ) -> bool {
        let CardPaint {
            theme,
            stack,
            scale,
            inputs,
            ..
        } = paint;

        let previous = self.drawn.take();
        let previous = previous.filter(|drawn| (drawn.0, drawn.1) == (stride, pixels.len()));

        if !reusable(stack, inputs) {
            return false;
        }

        let setting = (theme.clone(), scale, paint.shapes.frosting());

        if self.setting.as_ref() != Some(&setting) {
            self.sprites.clear();
            self.setting = Some(setting);
        }

        let previous = previous.map(|(_, _, areas)| areas);
        let fills = (stack, inputs.fading_fills);
        crate::overlaps::clear(pixels, (stride, scale), fills, previous.as_deref());

        // A fading card with no bar fill on it is faded as it is copied; the rest are
        // copied, get their bar fills, then fade.
        let filled = |card: &Card| inputs.fading_fills.iter().any(|f| f.intersects(card.area));
        let fading: Vec<_> = stack
            .cards
            .iter()
            .filter(|card| card.alpha > 0 && card.alpha < 255)
            .collect();

        for card in &fading {
            let alpha = if filled(card) { 255 } else { card.alpha };
            self.copy(&mut paint, pixels, stride, card, alpha);
        }

        if !inputs.fading_fills.is_empty() {
            Widgets::new(paint.text, theme, paint.shapes).draw(pixels, area, scale, |brush| {
                Stack::paint_timers(brush, inputs.fading_fills);
            });
        }

        for card in &fading {
            // Faded out, a card only clears what other fading cards left on it.
            if card.alpha > 0 && filled(card) {
                let at = sprite_rect(card.area, scale).union(card.area.scaled(scale));
                fade_rect(
                    pixels,
                    stride,
                    (at.x, at.y, at.width, at.height),
                    card.alpha,
                );
            }
        }

        self.overlaps.begin(paint.shapes.frosting());
        self.overlaps
            .fading((paint.text, theme, scale, stack, inputs), pixels, stride);
        self.overlaps
            .opaque((paint.text, theme, scale, stack, inputs), pixels, stride);

        for card in stack.cards.iter().filter(|card| card.alpha == 255) {
            self.copy(&mut paint, pixels, stride, card, 255);
        }

        self.overlaps.finish(pixels, stride);

        self.sprites
            .retain_mut(|sprite| std::mem::take(&mut sprite.used));
        // Bars, also those the frame paints after the cards, stay within their fills.
        let cards = stack
            .cards
            .iter()
            .filter(|card| card.alpha > 0)
            .map(|card| sprite_rect(card.area, scale).union(card.area.scaled(scale)));
        let bars = inputs
            .fills
            .iter()
            .chain(inputs.fading_fills)
            .map(|fill| fill.inset(-2).scaled(scale));
        let areas = cards.chain(bars).collect();
        self.drawn = Some((stride, pixels.len(), areas));
        true
    }

    /// Copy `card` from its sprite faded by `alpha`, painting the sprite first when none
    /// matches. A card faded out only adds its glass, as its fade clears its pixels.
    fn copy(
        &mut self,
        paint: &mut CardPaint<'_>,
        pixels: &mut [u32],
        stride: usize,
        card: &Card,
        alpha: u8,
    ) {
        let key = key(paint.stack, card, paint.inputs);
        let index = match self.sprites.iter().position(|sprite| sprite.key == key) {
            Some(index) => index,
            None => {
                let key = Key {
                    card: key.card,
                    item: key.item.map(Item::into_owned),
                    actions: key.actions,
                };
                let sprite = render(paint, &mut self.overlaps.shapes, key);
                self.sprites.push(sprite);
                self.sprites.len() - 1
            }
        };
        let sprite = &mut self.sprites[index];
        sprite.used = true;

        for &(shape, radius) in &sprite.frost {
            let at = Rect::new(
                shape.x + card.area.x,
                shape.y + card.area.y,
                shape.width,
                shape.height,
            );
            paint.shapes.frost_shape(at, radius);
        }

        if card.alpha > 0 {
            let rows = pixels.len() / stride.max(1);
            blit(
                pixels,
                (stride, rows),
                sprite_rect(card.area, paint.scale),
                (sprite, alpha),
            );
        }
    }
}

/// Copies can be used whenever no card holds a live reply field.
fn reusable(stack: &Stack, inputs: &Inputs<'_>) -> bool {
    let replying = |card: &Card| card.reply.is_some() && inputs.reply.id() == Some(card.id);

    stack.cards.iter().all(|card| !replying(card))
}

fn key<'a>(stack: &Stack, card: &Card, inputs: &Inputs<'a>) -> Key<'a> {
    let item = inputs
        .history
        .history()
        .iter()
        .find(|item| item.id == card.id && card.more.is_none());
    let actions = stack
        .targets
        .iter()
        .enumerate()
        .filter(|(_, target)| target.card == card.id)
        .filter_map(|(index, target)| {
            let mut state = inputs.pointer.state(index);
            state.focus = inputs.focus.current() == Some(index);
            let (kind, label) = if target.command == Command::More {
                (ActionKind::More, String::new())
            } else {
                let label = target.label.clone()?;
                let kind = if target.command == Command::Dismiss(target.card) {
                    ActionKind::Dismiss
                } else {
                    ActionKind::Choice
                };
                (kind, label)
            };

            Some(Action {
                area: Rect::new(
                    target.area.x - card.area.x,
                    target.area.y - card.area.y,
                    target.area.width,
                    target.area.height,
                ),
                label,
                kind,
                state,
                tint: inputs.tint.amount((target.card, index)).to_bits(),
            })
        })
        .collect();

    Key {
        card: card.shifted(-card.area.x, -card.area.y, 255),
        item: item.map(item_key),
        actions,
    }
}
