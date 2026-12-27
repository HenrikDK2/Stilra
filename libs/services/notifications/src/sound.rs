use std::{
    collections::BTreeMap,
    fs::File,
    path::{Path, PathBuf},
};

use stilra_dbus::Value;

/// One eligible sound hint.
#[derive(Debug)]
pub enum Sound {
    Name(String),
    File(PathBuf),
}

impl Sound {
    pub(crate) fn from_hints(hints: &BTreeMap<&str, &Value>, files: bool) -> Option<Self> {
        if let Some(Value::String(name)) = hints.get("sound-name")
            && !name.is_empty()
            && name.len() < 128
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
        {
            return Some(Self::Name(name.clone()));
        }

        let Value::String(file) = hints.get("sound-file")? else {
            return None;
        };

        if !files {
            return None;
        }

        Some(Self::File(crate::local_path(file)?))
    }

    pub fn open(&self) -> Option<File> {
        let regular = |path: &Path| {
            let file = stilra_sys::fs::open_regular(path).ok()?;
            (1..=4 * 1024 * 1024)
                .contains(&file.metadata().ok()?.len())
                .then_some(file)
        };

        match self {
            Self::File(path) => regular(path),
            Self::Name(name) => {
                for root in stilra_os_api::xdg::data_home()
                    .into_iter()
                    .chain(stilra_os_api::xdg::data_dirs())
                {
                    for extension in ["oga", "ogg", "wav"] {
                        let candidate = root
                            .join("sounds/freedesktop/stereo")
                            .join(format!("{name}.{extension}"));
                        if let Some(file) = regular(&candidate) {
                            return Some(file);
                        }
                    }
                }

                None
            }
        }
    }
}
