//! LZ77 match finder: hash chains over a 32 KiB window.

use super::tables::{MAX_MATCH, MIN_MATCH, WINDOW};

const HASH_BITS: u32 = 15;
const HASH_SIZE: usize = 1 << HASH_BITS;
const WINDOW_MASK: usize = WINDOW - 1;

/// Matches of the minimum length this far away cost more than literals.
const FAR_SHORT_MATCH: usize = 4096;

/// A literal byte, or a match of `length` bytes at `distance` bytes back.
#[derive(Clone, Copy)]
pub(super) struct Token(u32);

pub(super) enum Symbol {
    Literal(u8),
    Match { length: usize, distance: usize },
}

const MATCH_FLAG: u32 = 1 << 31;

impl Token {
    fn literal(byte: u8) -> Self {
        Self(u32::from(byte))
    }

    fn matched(length: usize, distance: usize) -> Self {
        Self(MATCH_FLAG | ((length - MIN_MATCH) as u32) << 16 | (distance - 1) as u32)
    }

    pub(super) fn symbol(self) -> Symbol {
        if self.0 & MATCH_FLAG == 0 {
            return Symbol::Literal(self.0 as u8);
        }

        Symbol::Match {
            length: ((self.0 >> 16) & 0xff) as usize + MIN_MATCH,
            distance: (self.0 & 0xffff) as usize + 1,
        }
    }
}

/// How hard the matcher searches.
#[derive(Clone, Copy)]
pub(super) struct Effort {
    /// Candidates examined per position.
    pub(super) chain: usize,
    /// A match this long is taken at once.
    pub(super) nice_length: usize,
    /// Try the next position before taking a match.
    pub(super) lazy: bool,
}

#[derive(Clone, Copy)]
struct Found {
    length: usize,
    distance: usize,
}

pub(super) struct Matcher<'a> {
    data: &'a [u8],
    effort: Effort,
    /// Most recent position + 1 per hash; 0 is empty.
    head: Vec<u32>,
    /// Previous position + 1 with the same hash, by position in the window.
    previous: Vec<u32>,
}

impl<'a> Matcher<'a> {
    pub(super) fn new(data: &'a [u8], effort: Effort) -> Self {
        Self {
            data,
            effort,
            head: vec![0; HASH_SIZE],
            previous: vec![0; WINDOW],
        }
    }

    /// Splits the data into tokens, handing them over in groups of `group`.
    pub(super) fn tokenize(&mut self, group: usize, mut sink: impl FnMut(&[Token])) {
        let length = self.data.len();
        // Start with a window of tokens per band. Literal-heavy blocks grow once.
        let mut tokens = Vec::with_capacity(group.min(WINDOW));
        let mut position = 0;
        let mut next_match = None;

        while position < length {
            if tokens.len() >= group {
                sink(&tokens);
                tokens.clear();
            }

            let found = next_match.take().or_else(|| self.longest(position));

            if let Some(found) = found {
                self.insert(position);

                next_match = self.better_next(position, found);

                if next_match.is_some() {
                    tokens.push(Token::literal(self.data[position]));
                    position += 1;
                    continue;
                }

                tokens.push(Token::matched(found.length, found.distance));

                for covered in position + 1..position + found.length {
                    self.insert(covered);
                }

                position += found.length;
            } else {
                self.insert(position);
                tokens.push(Token::literal(self.data[position]));
                position += 1;
            }
        }

        sink(&tokens);
    }

    /// Returns a better match that can be used after emitting one literal.
    fn better_next(&self, position: usize, found: Found) -> Option<Found> {
        if !self.effort.lazy || found.length >= self.effort.nice_length {
            return None;
        }

        self.longest(position + 1)
            .filter(|next| next.length > found.length)
    }

    fn hash(&self, position: usize) -> usize {
        let bytes = &self.data[position..position + MIN_MATCH];
        let value = u32::from(bytes[0]) | u32::from(bytes[1]) << 8 | u32::from(bytes[2]) << 16;

        (value.wrapping_mul(0x9e37_79b1) >> (32 - HASH_BITS)) as usize
    }

    fn insert(&mut self, position: usize) {
        if position + MIN_MATCH > self.data.len() {
            return;
        }

        let hash = self.hash(position);

        self.previous[position & WINDOW_MASK] = self.head[hash];
        self.head[hash] = position as u32 + 1;
    }

    fn longest(&self, position: usize) -> Option<Found> {
        let data = self.data;

        if position + MIN_MATCH > data.len() {
            return None;
        }

        let limit = MAX_MATCH.min(data.len() - position);
        let mut best = Found {
            length: MIN_MATCH - 1,
            distance: 0,
        };

        let mut candidate = self.head[self.hash(position)] as usize;
        let mut budget = self.effort.chain;

        while candidate != 0 && budget > 0 {
            let start = candidate - 1;
            let distance = position - start;

            if distance > WINDOW {
                break;
            }

            // The byte that would extend the best match rejects most candidates.
            if data[start + best.length] == data[position + best.length] {
                let length = common_prefix(&data[start..], &data[position..], limit);

                if length > best.length {
                    best = Found { length, distance };

                    if length >= self.effort.nice_length.min(limit) {
                        break;
                    }
                }
            }

            let next = self.previous[start & WINDOW_MASK] as usize;

            // Window slots are reused: a link pointing forward is stale.
            if next == 0 || next > start {
                break;
            }

            candidate = next;
            budget -= 1;
        }

        let long_enough = best.length > MIN_MATCH || best.distance <= FAR_SHORT_MATCH;

        (best.length >= MIN_MATCH && long_enough).then_some(best)
    }
}

/// Length of the common prefix of `earlier` and `later`, at most `limit`.
fn common_prefix(earlier: &[u8], later: &[u8], limit: usize) -> usize {
    let (left_words, left_tail) = earlier[..limit].as_chunks::<8>();
    let (right_words, right_tail) = later[..limit].as_chunks::<8>();

    for (index, (&left, &right)) in left_words.iter().zip(right_words).enumerate() {
        let difference = u64::from_le_bytes(left) ^ u64::from_le_bytes(right);

        if difference != 0 {
            return index * 8 + (difference.trailing_zeros() / 8) as usize;
        }
    }

    left_words.len() * 8
        + left_tail
            .iter()
            .zip(right_tail)
            .take_while(|(left, right)| left == right)
            .count()
}
