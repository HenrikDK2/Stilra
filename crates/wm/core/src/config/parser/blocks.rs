//! Configuration blocks: kinds, per-line entries, and conversion into `Config` when closed.

mod app;
mod columns;
mod keybinds;
mod layout;

use super::*;
use std::collections::BTreeMap;

/// Kind of a block, named by the first word of its header.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BlockKind {
    Layout,
    App,
    Keybinds,
    Gaps,
    Panel,
    Theme,
    Wallpaper,
    Window,
    Output,
    /// Read by the `files` process; the compositor skips the body, nested blocks included.
    Files,
    /// Unrecognized header word; its entries are read and ignored.
    Unknown,
}

impl BlockKind {
    pub(super) fn from_name(name: &str) -> Self {
        match name {
            "layout" => Self::Layout,
            "app" => Self::App,
            "keybinds" => Self::Keybinds,
            "gaps" => Self::Gaps,
            "panel" => Self::Panel,
            "theme" => Self::Theme,
            "wallpaper" => Self::Wallpaper,
            "window" => Self::Window,
            "output" => Self::Output,
            "files" => Self::Files,
            _ => Self::Unknown,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Layout => "layout",
            Self::App => "app",
            Self::Keybinds => "keybinds",
            Self::Gaps => "gaps",
            Self::Panel => "panel",
            Self::Theme => "theme",
            Self::Wallpaper => "wallpaper",
            Self::Window => "window",
            Self::Output => "output",
            Self::Files => "files",
            Self::Unknown => "unknown",
        }
    }

    pub(super) fn is_known(self) -> bool {
        self != Self::Unknown
    }

    /// Layout and app headers carry a name; every other header is the kind alone.
    pub(super) fn takes_name(self) -> bool {
        matches!(self, Self::Layout | Self::App)
    }

    /// Whether each setting may appear only once; keybinds list shortcuts instead.
    fn has_unique_settings(self) -> bool {
        !matches!(self, Self::Keybinds | Self::Unknown)
    }
}

/// An open block collecting its lines until the closing `}`.
pub(super) struct Block<'a> {
    /// Gaps set inside this block, or inside a `gaps` block nested in a layout.
    pub(super) gaps: Gaps,
    pub(super) kind: BlockKind,
    /// Block name, or the kind word for unnamed blocks; block diagnostics point here.
    pub(super) label: Word<'a>,
    /// Settings by key, for kinds with unique settings.
    pub(super) fields: BTreeMap<&'a str, Word<'a>>,
    /// Shortcuts bound so far in a keybinds block.
    seen_keys: BTreeSet<Combo>,
    /// Entries read so far; an app block without any is reported as empty.
    entries: usize,
    /// An unknown layout setting was already suggested as `columns`,
    /// so the missing-columns diagnostic would repeat it.
    suggested_columns: bool,
}

impl<'a> Block<'a> {
    pub(super) fn new(kind: BlockKind, label: Word<'a>) -> Self {
        Self {
            gaps: Gaps::default(),
            kind,
            label,
            fields: BTreeMap::new(),
            seen_keys: BTreeSet::new(),
            entries: 0,
            suggested_columns: false,
        }
    }

    /// Records one `key = value` line of this block.
    pub(super) fn setting(
        &mut self,
        key: Word<'a>,
        value: Word<'a>,
        config: &mut Config,
        modifier: u32,
        errors: &mut Vec<Diagnostic>,
    ) {
        if self.kind == BlockKind::Layout && !LAYOUT.contains(&key.text) {
            let diagnostic = key.unknown(SETTING, LAYOUT);
            self.suggested_columns |= diagnostic.suggestion.as_deref() == Some("columns");
            errors.push(diagnostic);
            return;
        }

        if self.kind.has_unique_settings() && self.fields.insert(key.text, value).is_some() {
            errors.push(key.problem(DUP_SETTING));
        }

        if matches!(self.kind, BlockKind::Panel | BlockKind::Theme) {
            panel::setting(self.kind, key, value, errors);
        } else {
            self.entry(key, value, config, modifier, errors);
        }
    }

    /// Applies the block to `config` once its closing `}` is read.
    pub(super) fn finish(self, config: &mut Config, errors: &mut Vec<Diagnostic>) {
        if self.kind == BlockKind::App && self.entries == 0 {
            errors.push(self.label.problem(EMPTY_APP));
        }

        match self.kind {
            BlockKind::Window => self.effects(errors).apply(&mut config.window),
            BlockKind::App => {
                let effects = self.effects(errors);
                self.finish_app(effects, config, errors);
            }
            BlockKind::Gaps => config.gaps = self.gaps,
            BlockKind::Wallpaper => config.wallpaper = super::wallpaper::parse(self, errors),
            BlockKind::Layout => self.finish_layout(config, errors),
            _ => {}
        }
    }

    /// Validates one entry and applies entries that take effect immediately.
    fn entry(
        &mut self,
        key: Word<'_>,
        value: Word<'_>,
        config: &mut Config,
        modifier: u32,
        errors: &mut Vec<Diagnostic>,
    ) {
        self.entries += 1;

        match self.kind {
            BlockKind::Gaps => self.gaps_entry(key, value, errors),
            BlockKind::Output => super::output(key, value, config, errors),
            BlockKind::Wallpaper => super::wallpaper::setting(key, errors),
            BlockKind::Keybinds => self.keybind_entry(key, value, config, modifier, errors),
            BlockKind::Window if !WINDOW.contains(&key.text) => {
                errors.push(key.unknown(SETTING, WINDOW));
            }
            BlockKind::App => self.app_entry(key, value, config, modifier, errors),
            _ => {}
        }
    }

    fn gaps_entry(&mut self, key: Word<'_>, value: Word<'_>, errors: &mut Vec<Diagnostic>) {
        let setting = match key.text {
            "inner" => &mut self.gaps.inner,
            "outer" => &mut self.gaps.outer,
            _ => {
                errors.push(key.unknown(SETTING, &["inner", "outer"]));
                return;
            }
        };

        if value.text.bytes().all(|byte| byte.is_ascii_digit()) {
            // Digits beyond the i32 range saturate instead of failing.
            *setting = Some(value.text.parse().unwrap_or(i32::MAX));
        } else {
            errors.push(value.error(
                "Enter a non-negative whole number of pixels.",
                "0 or more pixels",
            ));
        }
    }
}
