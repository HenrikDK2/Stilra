//! Line-based configuration parser that collects every diagnostic instead of stopping early.

use super::{
    App, Combo, Config, Layout, PassRule, XwaylandScale, action, command_words, workspace_index,
};

use crate::layout::Gaps;
use std::collections::BTreeSet;
pub use stilra_config::Diagnostic;
use stilra_config::{Alpha, DurationRule, Line, Units, Word, block_header, first_word};

mod animations;
mod blocks;
mod diagnostics;
mod effects;
mod idle;
mod names;
mod night;
mod output;
mod output_named;
mod panel;
mod shortcut;
mod wallpaper;

use blocks::{Block, BlockKind};
use diagnostics::*;
use names::*;
use output::setting as output;
use output_named::named_setting as output_named;
use shortcut::{combo, equals_position};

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

pub(super) fn parse(
    source: &str,
    modifier: u32,
    config: Config,
) -> Result<Config, Vec<Diagnostic>> {
    let mut parser = Parser::new(modifier, config);

    for (index, source) in source.lines().enumerate() {
        parser.line(Line {
            number: index + 1,
            source,
        });
    }

    parser.finish()
}

impl<'a> Parser<'a> {
    fn new(modifier: u32, config: Config) -> Self {
        Self {
            modifier,
            config,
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
        let text = panel::code(source, open_kind).trim();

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

        let block = Block::new(kind, label, named);
        let closed_on_same_line = word.text.ends_with('}');

        if closed_on_same_line && let Some(mut parent) = self.parent.take() {
            parent.close_nested(block, &mut self.config, &mut self.errors);
            self.block = Some(parent);
        } else if closed_on_same_line {
            block.finish(&mut self.config, &mut self.errors);
        } else {
            self.skipped_depth =
                usize::from(matches!(kind, BlockKind::Files | BlockKind::ImageViewer));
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
            self.errors.push(duplicate_block(label));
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
        if value.text == "@default" && TOP_ACCEPTS_DEFAULT.contains(&key.text) {
            return;
        }

        let is_command = matches!(key.text, "terminal" | "launcher" | "bell");

        if is_command && let Err(message) = command_words(value.text) {
            self.errors.push(value.error(message, COMMAND_EXPECTED));
            return;
        }

        match key.text {
            "allow-tearing" => match value.flag("a tearing policy", "on", "off") {
                Ok(allowed) => self.config.disable_tearing = !allowed,
                Err(problem) => self.errors.push(problem),
            },
            "focus-follows-mouse" => match value.flag("a focus policy", "yes", "no") {
                Ok(follows) => self.config.click_to_focus = !follows,
                Err(problem) => self.errors.push(problem),
            },
            "focus-indicator" => match super::IndicatorMode::parse(value.text) {
                Some(mode) => self.config.focus_indicator.mode = mode,
                None => self.errors.push(value.error(
                    "Enter a focus indicator mode.",
                    "context, always or off",
                )),
            },
            "focus-indicator-style" => match super::IndicatorStyle::parse(value.text) {
                Some(style) => self.config.focus_indicator.style = style,
                None => self.errors.push(value.error(
                    "Enter a focus indicator style.",
                    "outline or handle",
                )),
            },
            "animations" => self.animations_switch(value),
            "keyboard-layouts" => {
                let layouts = value.text.split(',').map(str::trim).collect::<Vec<_>>();

                if layouts.iter().any(|name| {
                    name.is_empty()
                        || !name
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
                }) {
                    self.errors.push(value.error(
                        "Invalid keyboard layouts.",
                        "comma-separated keyboard layout names",
                    ));
                } else {
                    self.config.keyboard_layouts = layouts.into_iter().map(str::to_owned).collect();
                }
            }
            "keyboard-keymap" => self.config.keyboard_keymap = Some(value.text.to_owned()),
            "workspace-swipe" => match value.flag("a swipe setting", "yes", "no") {
                Ok(on) => self.config.workspace_swipe = Some(on),
                Err(problem) => self.errors.push(problem),
            },
            "wallpaper" => match value.flag("a wallpaper setting", "on", "off") {
                Ok(on) => self.config.wallpaper_off = !on,
                Err(problem) => self.errors.push(problem),
            },
            "panel" | "notifications" => match value.flag("a component setting", "on", "off") {
                Ok(on) if key.text == "panel" => self.config.panel = Some(on),
                Ok(on) => self.config.notifications = Some(on),
                Err(problem) => self.errors.push(problem),
            },
            "terminal" => self.config.terminal = Some(value.text.into()),
            "launcher" => self.config.launcher = Some(value.text.into()),
            "bell" => self.config.bell = Some(value.text.into()),
            "profile-auto-dump" => match value.flag("a profile auto-dump setting", "on", "off") {
                Ok(enabled) => self.config.profile_auto_dump = Some(enabled),
                Err(problem) => self.errors.push(problem),
            },
            "bell-flash" => match value.flag("a visual bell setting", "on", "off") {
                Ok(enabled) => self.config.bell_flash = Some(enabled),
                Err(problem) => self.errors.push(problem),
            },
            "nested-host-key" => match super::HostKey::parse(value.text) {
                Some(key) => self.config.nested_host_key = key,
                None => self.errors.push(value.problem(HOST_KEY)),
            },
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
