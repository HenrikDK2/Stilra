//! Line-based configuration parser that collects every diagnostic instead of stopping early.

use super::{App, Combo, Config, Layout, PassRule, action, command_words, workspace_index};
use crate::layout::Gaps;
use std::collections::BTreeSet;

mod blocks;
mod diagnostics;
mod effects;
mod names;
mod output;
mod panel;
mod shortcut;
mod wallpaper;

use blocks::{Block, BlockKind};
pub use diagnostics::Diagnostic;
use diagnostics::*;
use names::*;
use output::setting as output;
use shortcut::combo;

const NANOS_PER_MILLISECOND: u64 = 1_000_000;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const NANOS_PER_MINUTE: u64 = 60 * NANOS_PER_SECOND;
const NANOS_PER_HOUR: u64 = 60 * NANOS_PER_MINUTE;

/// Identifies a block for duplicate detection.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct BlockIdentity<'a> {
    /// Label of the enclosing block for a nested block such as `gaps` in a layout.
    parent_label: Option<&'a str>,
    /// First word of the header, also for unknown kinds.
    kind_word: &'a str,
    label: &'a str,
}

/// Parser state while reading configuration lines in order.
struct Parser<'a> {
    /// Modifier bit that `Mod` stands for in shortcuts.
    modifier: u32,
    config: Config,
    errors: Vec<Diagnostic>,
    /// Innermost open block.
    block: Option<Block<'a>>,
    /// Enclosing block suspended while its nested block, such as `gaps` in a layout, is open.
    parent: Option<Block<'a>>,
    seen_blocks: BTreeSet<BlockIdentity<'a>>,
    /// Open braces inside a `files` block, counting its own; nonzero while its body is skipped.
    skipped_depth: usize,
}

pub(super) fn parse(source: &str, modifier: u32) -> Result<Config, Vec<Diagnostic>> {
    let mut parser = Parser::new(modifier);

    for (index, source) in source.lines().enumerate() {
        parser.line(Line {
            number: index + 1,
            source,
        });
    }

    parser.finish()
}

impl<'a> Parser<'a> {
    fn new(modifier: u32) -> Self {
        Self {
            modifier,
            config: Config::default(),
            errors: Vec::new(),
            block: None,
            parent: None,
            seen_blocks: BTreeSet::new(),
            skipped_depth: 0,
        }
    }

    fn line(&mut self, line: Line<'a>) {
        let source = line.source;
        let open_kind = self.block.as_ref().map(|block| block.kind);
        let start = panel::comment_start(source, open_kind);
        let end = start + uncomment(&source[start..]).len();
        let text = source[..end].trim();

        if text.is_empty() {
            return;
        }

        let word = Word { line, text };

        if self.skipped_depth > 0 {
            self.skip_line(word);
            return;
        }

        if text == "}" {
            self.close_block(word);
            return;
        }

        let first = first_word(text);

        if let Some(header) = block_header(text) {
            self.open_block(word, first, header);
        } else {
            self.setting(word, first);
        }
    }

    /// Reads a line of a skipped `files` body: tracks nested braces and closes
    /// the block at its own final `}`. Settings are not checked.
    fn skip_line(&mut self, word: Word<'a>) {
        let opens_nested_block = block_header(word.text).is_some() && !word.text.ends_with('}');

        if word.text == "}" {
            self.skipped_depth -= 1;

            if self.skipped_depth == 0 {
                self.close_block(word);
            }
        } else if opens_nested_block {
            self.skipped_depth += 1;
        }
    }

    fn close_block(&mut self, brace: Word<'a>) {
        let Some(closed) = self.block.take() else {
            self.errors.push(brace.problem(STRAY_CLOSE));
            return;
        };

        if let Some(mut parent) = self.parent.take() {
            parent.close_nested(closed, &mut self.config, &mut self.errors);
            self.block = Some(parent);
        } else {
            closed.finish(&mut self.config, &mut self.errors);
        }
    }

    /// Opens the block named by `header`, the line text before its `{`.
    /// `first` is the block kind word; a line ending in `}` opens and closes the block.
    fn open_block(&mut self, word: Word<'a>, first: &'a str, header: &'a str) {
        let kind = BlockKind::from_name(first);
        let open_kind = self.block.as_ref().map(|block| block.kind);
        let mut nested = kind.parent().is_some() && kind.parent() == open_kind;

        if nested {
            self.parent = self.block.take();
        } else if let Some(unclosed) = self.block.take() {
            self.errors.push(unclosed.label.problem(UNCLOSED_BLOCK));
            self.close_unclosed(unclosed);

            // A sibling of the unclosed nested block stays inside the same parent.
            nested = kind.parent().is_some()
                && kind.parent() == self.parent.as_ref().map(|parent| parent.kind);

            if !nested && let Some(parent) = self.parent.take() {
                self.errors.push(parent.label.problem(UNCLOSED_BLOCK));
                parent.finish(&mut self.config, &mut self.errors);
            }
        }

        let named = header.split_whitespace().nth(1).is_some();
        let label = self.check_header(word, first, header, nested);

        if !(kind.repeats_unnamed() && !named) {
            self.check_unique(first, label);
        }

        if kind == BlockKind::App && label.text.trim_matches('*').contains('*') {
            self.errors.push(label.problem(WILDCARD));
        }

        self.config.panel |= kind == BlockKind::Panel;

        let block = Block::new(kind, label, named);
        let closed_on_same_line = word.text.ends_with('}');

        if closed_on_same_line && let Some(mut parent) = self.parent.take() {
            parent.close_nested(block, &mut self.config, &mut self.errors);
            self.block = Some(parent);
        } else if closed_on_same_line {
            block.finish(&mut self.config, &mut self.errors);
        } else {
            self.skipped_depth = usize::from(kind == BlockKind::Files);
            self.block = Some(block);
        }
    }

    /// Reports a malformed header and returns the block label: its name, or the kind word.
    /// `nested` tells whether the block opens inside its parent kind.
    fn check_header(
        &mut self,
        word: Word<'a>,
        first: &'a str,
        header: &'a str,
        nested: bool,
    ) -> Word<'a> {
        let mut parts = header.split_whitespace();
        let kind = parts.next();
        let name = parts.next();
        let label = word.part(name.unwrap_or(first));

        match (kind.map(BlockKind::from_name), name, parts.next()) {
            (Some(kind), _, _) if kind.nested_only() && !nested => {
                self.errors.push(word.part(first).problem(NESTED_ONLY));
            }
            (Some(kind), _, None) if kind.is_known() && kind.accepts_name(name.is_some()) => {}
            (Some(kind), _, _) if kind.is_known() => self.errors.push(word.problem(HEADER)),
            _ => self
                .errors
                .push(word.part(first).unknown(BLOCK, BLOCK_NAMES)),
        }

        label
    }

    fn check_unique(&mut self, first: &'a str, label: Word<'a>) {
        let identity = BlockIdentity {
            parent_label: self.parent.as_ref().map(|parent| parent.label.text),
            kind_word: first,
            label: label.text,
        };

        if !self.seen_blocks.insert(identity) {
            self.errors.push(label.duplicate_block());
        }
    }

    /// Handles a `key = value` line inside a block or at the top level.
    fn setting(&mut self, word: Word<'a>, first: &'a str) {
        let text = word.text;
        let in_keybinds = self
            .block
            .as_ref()
            .is_some_and(|block| block.kind == BlockKind::Keybinds);
        let Some(equals) = equals_position(text, in_keybinds) else {
            self.errors.push(word.part(first).problem(MISSING_EQUALS));
            return;
        };

        let key = word.part(text[..equals].trim());
        let value = word.part(text[equals + 1..].trim());

        if value.text.is_empty() {
            self.errors.push(key.problem(MISSING_VALUE));
            return;
        }

        match self.block.as_mut() {
            Some(block) => block.setting(
                key,
                value,
                &mut self.config,
                self.modifier,
                &mut self.errors,
            ),
            None => self.top_level_setting(key, value),
        }
    }

    fn top_level_setting(&mut self, key: Word<'a>, value: Word<'a>) {
        let is_command = matches!(key.text, "terminal" | "launcher");

        if is_command && let Err(message) = command_words(value.text) {
            self.errors.push(value.error(message, COMMAND_EXPECTED));
            return;
        }

        match key.text {
            "allow-tearing" => match value.text {
                "on" => self.config.disable_tearing = false,
                "off" => self.config.disable_tearing = true,
                _ => self
                    .errors
                    .push(value.error("invalid tearing policy", "on or off")),
            },
            "terminal" => self.config.terminal = Some(value.text.into()),
            "launcher" => self.config.launcher = Some(value.text.into()),
            _ => self.errors.push(key.unknown(SETTING, TOP)),
        }
    }

    /// Applies a block left open: into its suspended parent when nested, else to the config.
    fn close_unclosed(&mut self, unclosed: Block<'a>) {
        match self.parent.as_mut() {
            Some(parent) => parent.close_nested(unclosed, &mut self.config, &mut self.errors),
            None => unclosed.finish(&mut self.config, &mut self.errors),
        }
    }

    /// Finishes a block left open at the end of the file and returns sorted diagnostics.
    fn finish(mut self) -> Result<Config, Vec<Diagnostic>> {
        if let Some(unclosed) = self.block.take() {
            self.errors.push(unclosed.label.problem(UNCLOSED_EOF));
            self.close_unclosed(unclosed);
        }

        if let Some(parent) = self.parent.take() {
            self.errors.push(parent.label.problem(UNCLOSED_EOF));
            parent.finish(&mut self.config, &mut self.errors);
        }

        let mut errors = self.errors;
        errors.sort_by_key(|diagnostic| (diagnostic.line, diagnostic.column));

        if errors.is_empty() {
            Ok(self.config)
        } else {
            Err(errors)
        }
    }
}

/// Returns `line` without its trailing `#` comment; `#` inside double quotes is kept.
fn uncomment(line: &str) -> &str {
    let mut quoted = false;
    let mut chars = line.char_indices().peekable();

    while let Some((index, character)) = chars.next() {
        match character {
            '"' => quoted = !quoted,
            '\\' if matches!(chars.peek(), Some((_, '"' | '\\'))) => {
                chars.next();
            }
            '#' if !quoted => return &line[..index],
            _ => {}
        }
    }

    line
}

/// Returns the leading word of a line, ending at whitespace, `=` or `{`.
fn first_word(text: &str) -> &str {
    text.split(|character: char| character.is_whitespace() || character == '=' || character == '{')
        .next()
        .unwrap()
}

/// Returns the header text before `{` when the line opens a block.
fn block_header(text: &str) -> Option<&str> {
    if text.contains('=') {
        return None;
    }

    text.strip_suffix('}')
        .unwrap_or(text)
        .trim_end()
        .strip_suffix('{')
}

/// Parses a whole number followed by one of `units`, each a suffix with its length in
/// nanoseconds. Units are tried in order, so `ms` must precede `m` and `s`.
fn duration_nanos(text: &str, units: &[(&str, u64)]) -> Option<u64> {
    units.iter().find_map(|&(unit, nanos)| {
        text.strip_suffix(unit)?
            .parse::<u64>()
            .ok()?
            .checked_mul(nanos)
    })
}

/// Finds the `=` separating key and value.
/// In `keybinds`, a leading `=` or one after `+` is the `=` key itself, not the separator.
fn equals_position(text: &str, in_keybinds: bool) -> Option<usize> {
    let key_end = if in_keybinds {
        text.find('=')
            .filter(|&index| index == 0 || text[..index].ends_with('+'))
            .map_or(0, |index| index + 1)
    } else {
        0
    };
    text[key_end..].find('=').map(|index| index + key_end)
}
