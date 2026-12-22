//! Configuration blocks: kinds, per-line entries, and conversion into `Config` when closed.

mod app;
mod columns;
mod input;
mod keybinds;
mod layout;
mod screenshare;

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
    Notifications,
    Theme,
    Wallpaper,
    Window,
    Animations,
    Idle,
    Output,
    Input,
    Gestures,
    /// Read by the `files` process; the compositor skips the body, nested blocks included.
    Files,
    /// Read by the `image-viewer` process; the compositor skips the body.
    ImageViewer,
    TaskManager,
    Screenshare,
    /// Nested in `screenshare`: one exclude rule or preset.
    Exclude,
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
            "notifications" => Self::Notifications,
            "theme" => Self::Theme,
            "wallpaper" => Self::Wallpaper,
            "window" => Self::Window,
            "animations" => Self::Animations,
            "idle" => Self::Idle,
            "output" => Self::Output,
            "input" => Self::Input,
            "gestures" => Self::Gestures,
            "files" => Self::Files,
            "image-viewer" => Self::ImageViewer,
            "task-manager" => Self::TaskManager,
            "screenshare" => Self::Screenshare,
            "exclude" => Self::Exclude,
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
            Self::Notifications => "notifications",
            Self::Theme => "theme",
            Self::Wallpaper => "wallpaper",
            Self::Window => "window",
            Self::Animations => "animations",
            Self::Idle => "idle",
            Self::Output => "output",
            Self::Input => "input",
            Self::Gestures => "gestures",
            Self::Files => "files",
            Self::ImageViewer => "image-viewer",
            Self::TaskManager => "task-manager",
            Self::Screenshare => "screenshare",
            Self::Exclude => "exclude",
            Self::Unknown => "unknown",
        }
    }

    pub(super) fn is_known(self) -> bool {
        self != Self::Unknown
    }

    /// Whether a header of this kind may carry a name (`named`) or not.
    /// Layout and app headers need one, exclude headers may have one,
    /// every other header is the kind alone.
    pub(super) fn accepts_name(self, named: bool) -> bool {
        match self {
            Self::Layout | Self::App | Self::Input => named,
            Self::Output | Self::Wallpaper | Self::Exclude => true,
            _ => !named,
        }
    }

    /// The name in a block header, and whether the header has words this kind cannot take.
    /// A monitor's name may have spaces.
    pub(super) fn name_in(self, header: &str) -> (Option<&str>, bool) {
        let takes_monitor = matches!(self, Self::Output | Self::Wallpaper);

        if takes_monitor && let Some((_, name)) = stilra_config::monitor_header(header) {
            return (name, false);
        }

        let mut words = header.split_whitespace().skip(1);
        let name = words.next();

        (name, takes_monitor || words.next().is_some())
    }

    /// Kind of block this kind opens inside of; its `}` returns to the enclosing block.
    pub(super) fn parent(self) -> Option<Self> {
        match self {
            Self::Gaps => Some(Self::Layout),
            Self::Exclude => Some(Self::Screenshare),
            _ => None,
        }
    }

    /// Whether the kind is valid only inside its parent kind; `gaps` also stands alone.
    pub(super) fn nested_only(self) -> bool {
        self == Self::Exclude
    }

    /// Whether unnamed blocks of this kind may repeat without a duplicate error.
    pub(super) fn repeats_unnamed(self) -> bool {
        self == Self::Exclude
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
    /// Whether the header carries a name; otherwise `label` is the kind word.
    pub(super) named: bool,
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
    pub(super) fn new(kind: BlockKind, label: Word<'a>, named: bool) -> Self {
        Self {
            gaps: Gaps::default(),
            kind,
            label,
            named,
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
        modifier: crate::keymap::Mods,
        errors: &mut Vec<Diagnostic>,
    ) {
        if self.kind == BlockKind::Layout && !LAYOUT.contains(&key.text) {
            let diagnostic = key.unknown("a layout setting", LAYOUT);
            self.suggested_columns |= diagnostic.suggestion.as_deref() == Some("columns");
            errors.push(diagnostic);
            return;
        }

        if self.kind.has_unique_settings() && self.fields.insert(key.text, value).is_some() {
            errors.push(key.problem(DUP_SETTING));
        }

        if self.kind == BlockKind::Panel && key.text == "enabled" && value.text != "@default" {
            match value.flag("a panel setting", "yes", "no") {
                Ok(on) => config.panel = Some(on),
                Err(problem) => errors.push(problem),
            }
        }

        if matches!(self.kind, BlockKind::Panel | BlockKind::Theme) {
            panel::setting(self.kind, key, value, errors);
        } else {
            self.entry(key, value, config, modifier, errors);
        }
    }

    /// Applies the block to `config` once its closing `}` is read.
    pub(super) fn finish(mut self, config: &mut Config, errors: &mut Vec<Diagnostic>) {
        if self.kind == BlockKind::App && self.entries == 0 {
            errors.push(self.label.problem(EMPTY_APP));
        }

        match self.kind {
            BlockKind::Panel if !self.fields.contains_key("enabled") => {
                config.panel.get_or_insert(true);
            }
            BlockKind::Theme => config.theme.apply(
                self.fields
                    .into_iter()
                    .map(|(key, value)| (key, value.text)),
                |_, _| {},
            ),
            BlockKind::Window => {
                self.effects(errors).apply(&mut config.window);

                if let Some(value) = self.fields.get("tile-drag-key")
                    && !value.text.eq_ignore_ascii_case("shift")
                {
                    if let Some(key) =
                        super::super::HostKey::parse(value.text).filter(|key| key.code != 1)
                    {
                        config.keys.tile_drag_key = Some(key.code);
                    } else {
                        errors.push(value.problem((
                            "invalid tile drag key",
                            "Shift or a key other than Escape",
                        )));
                    }
                }
            }
            BlockKind::Animations => config.animations = self.animations(config.animations, errors),
            BlockKind::Idle => config.idle = self.idle(config.idle, errors),
            BlockKind::App => {
                let effects = self.effects(errors);
                self.finish_app(effects, config, errors);
            }
            BlockKind::Gaps => {
                config.gaps.inner = self.gaps.inner.filter(|gap| *gap != 0);
                config.gaps.outer = self.gaps.outer.filter(|gap| *gap != 0);
            }
            // Named output blocks carry no night light keys; only the shared
            // block sets it, so a later `output NAME { }` must not clear it.
            BlockKind::Output if !self.named => {
                self.fields
                    .retain(|key, value| !super::output::is_unset(key, value.text));
                config.color.night = super::night::parse(&self.fields, errors);
            }
            BlockKind::Input => self.finish_input(config, errors),
            BlockKind::Gestures => self.finish_gestures(config, errors),
            BlockKind::Wallpaper => super::wallpaper::finish(self, config, errors),
            BlockKind::Layout => self.finish_layout(config, errors),
            BlockKind::Exclude => self.finish_exclude(config, errors),
            _ => {}
        }
    }

    /// Takes in a nested block closed inside this one.
    pub(super) fn close_nested(
        &mut self,
        nested: Self,
        config: &mut Config,
        errors: &mut Vec<Diagnostic>,
    ) {
        if nested.kind == BlockKind::Gaps {
            self.gaps = nested.gaps;
        } else {
            nested.finish(config, errors);
        }
    }

    /// Validates one entry and applies entries that take effect immediately.
    fn entry(
        &mut self,
        key: Word<'_>,
        value: Word<'_>,
        config: &mut Config,
        modifier: crate::keymap::Mods,
        errors: &mut Vec<Diagnostic>,
    ) {
        self.entries += 1;

        match self.kind {
            BlockKind::Gaps => self.gaps_entry(key, value, errors),
            BlockKind::Output if self.named => {
                super::output_named(self.label.text, key, value, config, errors);
            }
            BlockKind::Output => super::output(key, value, config, errors),
            BlockKind::Wallpaper => super::wallpaper::setting(key, errors),
            BlockKind::TaskManager => {
                if key.text != "initial-view" {
                    errors.push(key.unknown("a Task Manager setting", &["initial-view"]));
                } else if !stilra_config::TASK_MANAGER_VIEWS.contains(&value.text) {
                    errors.push(
                        value.unknown("a Task Manager view", stilra_config::TASK_MANAGER_VIEWS),
                    );
                }
            }
            BlockKind::Keybinds => self.keybind_entry(key, value, config, modifier, errors),
            BlockKind::Window if !WINDOW.contains(&key.text) => {
                errors.push(key.unknown("a window setting", WINDOW));
            }
            BlockKind::Animations if !ANIMATIONS.contains(&key.text) => {
                errors.push(key.unknown("an animations setting", ANIMATIONS));
            }
            BlockKind::Input if !INPUT.contains(&key.text) => {
                errors.push(key.unknown("an input setting", INPUT));
            }
            BlockKind::Idle if !IDLE.contains(&key.text) => {
                errors.push(key.unknown("an idle setting", IDLE));
            }
            BlockKind::Exclude if !EXCLUDE.contains(&key.text) => {
                errors.push(key.unknown("an exclude setting", EXCLUDE));
            }
            BlockKind::App => self.app_entry(key, value, config, modifier, errors),
            BlockKind::Screenshare => self.screenshare_entry(key, value, config, errors),
            _ => {}
        }
    }

    fn gaps_entry(&mut self, key: Word<'_>, value: Word<'_>, errors: &mut Vec<Diagnostic>) {
        let setting = match key.text {
            "inner" => &mut self.gaps.inner,
            "outer" => &mut self.gaps.outer,
            _ => {
                errors.push(key.unknown("a gaps setting", &["inner", "outer"]));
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
