use std::{
    env,
    path::{Path, PathBuf},
};

use files_core::{Column, Sort};
use files_ops::{
    compress::{ArchiveFormat, Levels},
    extract::HereMode,
};

use stilra_app::{image_view::ImageMotion, ui::Look};
use stilra_config::{block_header, uncomment};
use stilra_os::xdg;

use super::{
    bindings::{Action, Binding},
    grid::Grid,
};

pub(super) struct Settings {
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
    pub menu: super::menu::Layout,
    pub editor: Option<String>,
    pub actions: Vec<super::menu::Custom>,
    pub image_motion: ImageMotion,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DeviceRows {
    All,
    Mounted,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Animations {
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
        if env::var_os("WM_TEST_ANIMATIONS").is_some_and(|value| value == "off") {
            *self = Self::Off;
        }
    }
}

impl Settings {
    pub fn sidebar_edge(&self) -> i32 {
        self.sidebar_width.unwrap_or(super::sidebar::DEFAULT_WIDTH)
    }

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
            double_click_ms: super::click::desktop_interval().unwrap_or(super::click::DEFAULT_MS),
            hidden: false,
            single_click: false,
            translucent: false,
            terminal: vec![stilra_desktop::default_terminal().into()],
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
            image_motion: ImageMotion::from_config(source),
        }
    }

    pub fn parse(source: &str) -> Self {
        let mut settings = Self::initial(source);
        let mut blocks = Vec::new();
        let (mut terminal, mut inherited_terminal) = (None, None);

        for (index, line) in source.lines().enumerate() {
            let line = uncomment(line).trim();

            if let Some(header) = block_header(line) {
                if !line.ends_with('}') {
                    blocks.push(header.trim());
                }

                continue;
            }

            if line == "}" {
                blocks.pop();
                continue;
            }

            let Some((key, value)) = line
                .split_once('=')
                .map(|(key, value)| (key.trim(), value.trim()))
            else {
                continue;
            };

            let valid = match blocks.as_slice() {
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
                _ => true,
            };

            if !valid {
                stilra_log::warn!(
                    "config",
                    "files: config line {}: invalid setting {key} = {value}",
                    index + 1
                );
            }
        }

        settings.finish_actions();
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

        settings
    }

    fn device_setting(&mut self, key: &str, value: &str) -> bool {
        match key {
            "hide" => {
                self.hidden_mounts = command(value).unwrap_or_default();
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

    pub(super) fn apply(&mut self, key: &str, value: &str) -> bool {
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
            "details-widths" => {
                let Some(widths) = super::list::parse_widths(value) else {
                    return false;
                };

                self.details_widths = Some(widths);
                return true;
            }
            "double-click" => {
                let Some(ms) = value
                    .parse()
                    .ok()
                    .filter(|ms| super::click::RANGE_MS.contains(ms))
                else {
                    return false;
                };

                self.double_click_ms = ms;
                return true;
            }
            "sidebar-width" => {
                let Some(width) = value
                    .parse()
                    .ok()
                    .filter(|width| super::sidebar::WIDTHS.contains(width))
                else {
                    return false;
                };

                self.sidebar_width = Some(width);
                return true;
            }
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

fn yes_no(value: &str) -> Option<bool> {
    match value {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

fn command(value: &str) -> Option<Vec<String>> {
    stilra_config::command_words(value).ok()
}
