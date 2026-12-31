use std::{
    env,
    path::{Path, PathBuf},
};

mod actions;
mod layout;

use files_core::{Column, Sort};
use files_dialogs::grid::Grid;
use files_menu::{
    Custom, Layout as MenuLayout,
    bindings::{Action, Binding},
};
use files_ops::{
    compress::{ArchiveFormat, Levels},
    extract::HereMode,
};

use stilra_config::{Look, visit_entries, yes_no};
use stilra_os_api::xdg;

pub struct Settings {
    pub look: Look,
    pub grid: Grid,
    pub animations: Animations,
    pub sort: Sort,
    pub details_widths: Option<[i32; 4]>,
    pub sidebar_width: Option<i32>,
    pub double_click_ms: u32,
    pub hidden: bool,
    pub single_click: bool,
    pub translucent: bool,
    pub terminal: Vec<String>,
    pub archiver: Vec<String>,
    pub extract_here: HereMode,
    pub bookmarks: Option<PathBuf>,
    pub hidden_mounts: Vec<String>,
    pub device_rows: DeviceRows,
    pub bindings: Vec<(Binding, Option<Action>)>,
    pub compress_format: ArchiveFormat,
    pub compress_levels: Levels,
    pub menu: MenuLayout,
    pub editor: Option<String>,
    pub actions: Vec<Custom>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeviceRows {
    All,
    Mounted,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Animations {
    On,
    Off,
}

impl Animations {
    fn set(&mut self, enabled: Option<bool>) -> bool {
        enabled.is_some_and(|enabled| {
            *self = if enabled { Self::On } else { Self::Off };
            true
        })
    }

    fn apply_test_override(&mut self) {
        if stilra_sys::test_var!("WM_TEST_ANIMATIONS").is_some_and(|value| value == "off") {
            *self = Self::Off;
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        Self::parse(&stilra_config::read_to_string(path).unwrap_or_default())
    }

    fn initial(source: &str) -> Self {
        Self {
            look: Look::parse(source),
            grid: Grid::default(),
            animations: Animations::On,
            sort: Sort::default(),
            details_widths: None,
            sidebar_width: None,
            double_click_ms: crate::click::desktop_interval().unwrap_or(crate::click::DEFAULT_MS),
            hidden: false,
            single_click: false,
            translucent: true,
            terminal: vec![stilra_desktop_entries::default_terminal().into()],
            archiver: vec!["bsdtar".into()],
            extract_here: HereMode::Smart,
            bookmarks: xdg::config_home().map(|path| path.join("gtk-3.0/bookmarks")),
            hidden_mounts: Vec::new(),
            device_rows: DeviceRows::All,
            bindings: Vec::new(),
            compress_format: ArchiveFormat::default(),
            compress_levels: Levels::default(),
            menu: Default::default(),
            editor: None,
            actions: Vec::new(),
        }
    }

    pub fn parse(source: &str) -> Self {
        Self::candidate(source).0
    }

    pub fn reload(path: &Path) -> Option<Self> {
        let source = stilra_config::read_to_string(path)
            .map_err(|error| stilra_log::warn!("config", "files: {}: {error}", path.display()))
            .ok()?;
        let (settings, valid) = Self::candidate(&source);
        valid.then_some(settings)
    }

    fn candidate(source: &str) -> (Self, bool) {
        let mut settings = Self::initial(source);
        let (mut terminal, mut inherited_terminal) = (None, None);

        let mut accepted = true;
        let balanced = visit_entries(source, |blocks, entry| {
            let Some((key, value)) = entry.setting() else {
                if blocks.first() == Some(&"files") || blocks.is_empty() {
                    accepted = false;
                }
                return;
            };
            let valid = match blocks {
                [] if key == "terminal" => {
                    inherited_terminal = command(value);
                    inherited_terminal.is_some()
                }
                [] if key == "animations" => settings.animations.set(match value {
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => None,
                }),
                ["animations"] if key == "enabled" => settings.animations.set(yes_no(value)),
                ["files"] => match key {
                    "terminal" if value == "inherit" => {
                        terminal = None;
                        true
                    }
                    "terminal" => {
                        terminal = command(value);
                        terminal.is_some()
                    }
                    _ => settings.apply(key, value),
                },
                ["files", "devices"] => settings.device_setting(key, value),
                ["files", "keys"] => settings.add_binding(key, value),
                ["files", "menu"] => settings.menu_setting(key, value),
                ["files", "compress-level"] => settings.compress_levels.set(key, value),
                ["files", block] if block.starts_with("action ") => {
                    settings.action_setting(block["action ".len()..].trim(), key, value)
                }
                ["files", ..] => false,
                _ => true,
            };

            if !valid {
                accepted = false;
                stilra_log::warn!(
                    "config",
                    "files: config line {}: invalid setting {key} = {value}",
                    entry.line.number
                );
            }
        });

        accepted &= settings.finish_actions();
        settings.animations.apply_test_override();

        if let Some(terminal) = terminal
            .or_else(|| {
                env::var("WM_TERMINAL")
                    .ok()
                    .and_then(|value| command(&value))
            })
            .or(inherited_terminal)
        {
            settings.terminal = terminal;
        }

        (settings, balanced && accepted)
    }

    fn device_setting(&mut self, key: &str, value: &str) -> bool {
        match key {
            "hide" => {
                let Some(mounts) = command(value) else {
                    return false;
                };

                self.hidden_mounts = mounts;
                true
            }
            "show-unmounted" => yes_no(value).is_some_and(|show| {
                self.device_rows = if show {
                    DeviceRows::All
                } else {
                    DeviceRows::Mounted
                };
                true
            }),
            _ => true,
        }
    }

    fn add_binding(&mut self, key: &str, value: &str) -> bool {
        let Some(binding) = Binding::parse(key) else {
            return false;
        };

        let action = Action::from_name(value);

        if action.is_none() && value != "none" {
            return false;
        }

        self.bindings.retain(|(previous, _)| *previous != binding);
        self.bindings.push((binding, action));

        true
    }

    pub fn apply(&mut self, key: &str, value: &str) -> bool {
        if key == "editor" {
            let words = command(value).unwrap_or_default();

            return match words.as_slice() {
                [word] if word == "auto" => {
                    self.editor = None;
                    true
                }
                [word] => {
                    self.editor = Some(word.clone());
                    true
                }
                _ => false,
            };
        }

        if let Some(applied) = self.layout_setting(key, value) {
            return applied;
        }

        if key == "archiver" {
            let Some(arguments) = command(value).filter(|arguments| !arguments.is_empty()) else {
                return false;
            };

            self.archiver = arguments;
            return true;
        }

        let toggle = match key {
            "extract-here" if matches!(value, "smart" | "flat") => {
                self.extract_here = if value == "flat" {
                    HereMode::Flat
                } else {
                    HereMode::Smart
                };
                return true;
            }
            "hidden" => &mut self.hidden,
            "single-click" => &mut self.single_click,
            "translucent" => &mut self.translucent,
            "folders-first" => &mut self.sort.folders_first,
            "sort" => return self.sort(value),
            "compress-format" => {
                let Some(format) = ArchiveFormat::parse(value) else {
                    return false;
                };

                self.compress_format = format;
                return true;
            }
            "bookmarks" if value == "gtk" || value == "own" => {
                self.bookmarks = if value == "gtk" {
                    xdg::config_home().map(|path| path.join("gtk-3.0/bookmarks"))
                } else {
                    xdg::state_home().map(|path| path.join("wm/files-bookmarks"))
                };
                return true;
            }
            "view" | "list-size" | "grid-size" | "thumbnails" | "thumbnail-max"
            | "thumbnail-pixels" | "thumbnail-cache" => return self.grid.setting(key, value),
            _ => return false,
        };

        let Some(value) = yes_no(value) else {
            return false;
        };

        *toggle = value;

        true
    }

    fn sort(&mut self, value: &str) -> bool {
        let (name, descending) = value
            .strip_suffix(" desc")
            .map_or((value, false), |name| (name, true));
        let column = match name {
            "name" => Column::Name,
            "size" => Column::Size,
            "modified" => Column::Modified,
            "type" => Column::Type,
            _ => return false,
        };

        self.sort = Sort {
            column,
            descending,
            ..self.sort
        };

        true
    }
}

fn command(value: &str) -> Option<Vec<String>> {
    stilra_config::command_words(value).ok()
}

#[cfg(test)]
mod tests;

#[test]
fn invalid_device_quotes_reject_candidate() {
    let (mut settings, ok) = Settings::candidate("files {\n devices {\n hide = data\n }\n}\n");
    assert!(ok);
    assert!(!settings.device_setting("hide", "\"missing"));
    assert_eq!(settings.hidden_mounts, ["data"]);
    assert!(!Settings::candidate("files {\n devices {\n hide = \"missing\n }\n}\n").1);
}
