//! Card pixels painted once and copied while the card only moves or fades, so an animation
//! frame costs a copy per card instead of a repaint. Used only where the copy is the same
//! pixels a repaint gives: cards at whole physical pixels and no live reply field. Where
//! cards overlap, the overlap is repainted.

use crate::{
    body::spans,
    frame::Inputs,
    motion::{fade_into, fade_rect},
    overlaps::Overlaps,
    toast::{Card, Command, Stack},
};
use stilra_notifications::Notification;
use stilra_ui::{
    Rect, Scale, Shapes, Text, Theme, interact::State, text::spans::Span, widgets::Widgets,
};

/// Everything a card's pixels depend on besides its position and fade.
#[derive(PartialEq)]
struct Key {
    /// The card moved to the origin, opaque.
    card: Card,
    item: Option<Item>,
    actions: Vec<Action>,
}

#[derive(PartialEq)]
struct Item {
    app: String,
    body: String,
    spans: Vec<Span>,
    image: Option<(u32, u32, usize, bool, Vec<u8>)>,
    progress: Option<u8>,
}

#[derive(PartialEq)]
struct Action {
    area: Rect,
    label: String,
    dismiss: bool,
    state: State,
    tint: u32,
}

struct Sprite {
    key: Key,
    width: usize,
    pixels: Vec<u32>,
    /// Glass shapes the card registers, relative to its origin.
    frost: Vec<(Rect, i32)>,
    used: bool,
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
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Clear `pixels` and paint the stack's cards from their sprites, fading those that
    /// fade, and repaint only where cards overlap; false, with nothing touched, when a copy
    /// could differ from painting the stack.
    pub fn paint(
        &mut self,
        (text, theme, shapes): (&mut Text, &Theme, &mut Shapes),
        pixels: &mut [u32],
        (area, scale, stride): (Rect, Scale, usize),
        stack: &Stack,
        inputs: &Inputs<'_>,
    ) -> bool {
        let previous = self.drawn.take();
        let previous = previous.filter(|drawn| (drawn.0, drawn.1) == (stride, pixels.len()));
        if !reusable(stack, scale, inputs) {
            return false;
        }

        let setting = (theme.clone(), scale, shapes.frosting());
        if self.setting.as_ref() != Some(&setting) {
            self.sprites.clear();
            self.setting = Some(setting);
        }

        let previous = previous.map(|(_, _, areas)| areas);
        let fills = (stack, inputs.fading_fills);
        crate::overlaps::clear(pixels, (stride, scale), fills, previous.as_deref());
        let rows = pixels.len() / stride.max(1);

        // A fading card with no bar fill on it is faded as it is copied; the rest are
        // copied, get their bar fills, then fade.
        let geometry = (stride, rows, scale);
        let filled = |card: &Card| inputs.fading_fills.iter().any(|f| f.intersects(card.area));
        let fading: Vec<_> = stack.cards.iter().filter(|card| card.alpha < 255).collect();
        for card in &fading {
            let alpha = if filled(card) { 255 } else { card.alpha };
            self.copy(
                (text, theme, shapes),
                pixels,
                geometry,
                (stack, card, alpha),
                inputs,
            );
        }
        if !inputs.fading_fills.is_empty() {
            Widgets::new(text, theme, shapes).draw(pixels, area, scale, |brush| {
                Stack::paint_timers(brush, inputs.fading_fills);
            });
        }
        for card in &fading {
            // Faded out, a card only clears what other fading cards left on it.
            let shown = |other: &&Card| other.alpha > 0 && other.area.intersects(card.area);
            let cleared = card.alpha == 0 && (filled(card) || fading.iter().any(shown));
            if cleared || (card.alpha > 0 && filled(card)) {
                let at = card.area.scaled(scale);
                fade_rect(
                    pixels,
                    stride,
                    (at.x, at.y, at.width, at.height),
                    card.alpha,
                );
            }
        }

        self.overlaps.begin(shapes.frosting());
        self.overlaps
            .fading((text, theme, scale, stack, inputs), pixels, stride);
        self.overlaps
            .opaque((text, theme, scale, stack, inputs), pixels, stride);
        for card in stack.cards.iter().filter(|card| card.alpha == 255) {
            self.copy(
                (text, theme, shapes),
                pixels,
                geometry,
                (stack, card, 255),
                inputs,
            );
        }
        self.overlaps.finish(pixels, stride);

        self.sprites
            .retain_mut(|sprite| std::mem::take(&mut sprite.used));
        // Bars, also those the frame paints after the cards, stay within their fills.
        let cards = stack
            .cards
            .iter()
            .filter(|card| card.alpha > 0)
            .map(|card| card.area);
        let bars = inputs
            .fills
            .iter()
            .chain(inputs.fading_fills)
            .map(|fill| fill.inset(-2));
        let areas = cards.chain(bars).map(|at| at.scaled(scale)).collect();
        self.drawn = Some((stride, pixels.len(), areas));
        true
    }

    /// Copy `card` from its sprite faded by `alpha`, painting the sprite first when none
    /// matches. A card faded out only adds its glass, as its fade clears its pixels.
    fn copy(
        &mut self,
        (text, theme, shapes): (&mut Text, &Theme, &mut Shapes),
        pixels: &mut [u32],
        (stride, rows, scale): (usize, usize, Scale),
        (stack, card, alpha): (&Stack, &Card, u8),
        inputs: &Inputs<'_>,
    ) {
        let key = key(stack, card, inputs);
        let index = match self.sprites.iter().position(|sprite| sprite.key == key) {
            Some(index) => {
                for &(shape, radius) in &self.sprites[index].frost {
                    let at = Rect::new(
                        shape.x + card.area.x,
                        shape.y + card.area.y,
                        shape.width,
                        shape.height,
                    );
                    shapes.frost_shape(at, radius);
                }
                index
            }
            None => {
                let sprite = render((text, theme, shapes), stack, card, key, scale, inputs);
                self.sprites.push(sprite);
                self.sprites.len() - 1
            }
        };
        let sprite = &mut self.sprites[index];
        sprite.used = true;
        if card.alpha > 0 {
            blit(
                pixels,
                (stride, rows),
                card.area.scaled(scale),
                (sprite, alpha),
            );
        }
    }
}

/// Copies equal repaints when every card sits at whole physical pixels and none holds the
/// live reply field.
fn reusable(stack: &Stack, scale: Scale, inputs: &Inputs<'_>) -> bool {
    let whole = |logical: i32| (i64::from(logical) * i64::from(scale.units())) % 120 == 0;
    let replying = |card: &Card| card.reply.is_some() && inputs.reply.id() == Some(card.id);

    stack
        .cards
        .iter()
        .all(|card| whole(card.area.x) && whole(card.area.y) && !replying(card))
}

fn key(stack: &Stack, card: &Card, inputs: &Inputs<'_>) -> Key {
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

            Some(Action {
                area: Rect::new(
                    target.area.x - card.area.x,
                    target.area.y - card.area.y,
                    target.area.width,
                    target.area.height,
                ),
                label: target.label.clone()?,
                dismiss: target.command == Command::Dismiss(target.card),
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

fn item_key(item: &Notification) -> Item {
    Item {
        app: item.app.clone(),
        body: item.body.clone(),
        spans: spans(item),
        image: item.image.as_ref().map(|image| {
            let (width, height) = (image.width, image.height);
            (
                width,
                height,
                image.stride,
                image.alpha,
                image.pixels.clone(),
            )
        }),
        progress: item.progress,
    }
}

/// Paint `card` and its actions alone into a buffer the size of the card.
fn render(
    (text, theme, shapes): (&mut Text, &Theme, &mut Shapes),
    stack: &Stack,
    card: &Card,
    key: Key,
    scale: Scale,
    inputs: &Inputs<'_>,
) -> Sprite {
    let physical = card.area.scaled(scale);
    let width = physical.width.max(0) as usize;
    let mut pixels = vec![0; width * physical.height.max(0) as usize];
    let before = shapes.frost_shapes().len();

    Widgets::new(text, theme, shapes).draw(&mut pixels, card.area, scale, |brush| {
        Stack::paint_card(brush, card, inputs.history, inputs.reply);
        stack.paint_actions(brush, (inputs.pointer, inputs.tint), inputs.focus, |c| {
            c.id == card.id
        });
    });

    let frost = shapes.frost_shapes()[before..]
        .iter()
        .map(|&(shape, radius)| {
            let at = Rect::new(
                shape.x - card.area.x,
                shape.y - card.area.y,
                shape.width,
                shape.height,
            );
            (at, radius)
        })
        .collect();

    Sprite {
        key,
        width,
        pixels,
        frost,
        used: false,
    }
}

/// Copy the sprite, faded by `alpha`, to its physical place `at`, clipped to the
/// `(stride, rows)` surface.
fn blit(
    pixels: &mut [u32],
    (stride, rows): (usize, usize),
    at: Rect,
    (sprite, alpha): (&Sprite, u8),
) {
    let (left, top) = (at.x.max(0), at.y.max(0));
    let right = (at.x + sprite.width as i32).min(stride as i32);
    let height = (sprite.pixels.len() / sprite.width.max(1)) as i32;
    let bottom = (at.y + height).min(rows as i32);

    if right <= left || bottom <= top {
        return;
    }

    let span = (right - left) as usize;
    for row in top..bottom {
        let source = (row - at.y) as usize * sprite.width + (left - at.x) as usize;
        let target = row as usize * stride + left as usize;
        fade_into(
            &mut pixels[target..target + span],
            &sprite.pixels[source..source + span],
            alpha,
        );
    }
}
