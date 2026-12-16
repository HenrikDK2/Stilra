//! The desktop around every case: built-in defaults plus the standard wallpaper.
//!
//! The template is `tools/fixtures/standard-config`, shared with the booted journeys and
//! `just session`, and the image is `tools/fixtures/wallpaper.png`. A case's own config is
//! appended after the template and may add only what the case needs functionally, never how
//! the desktop looks. The wallpaper is the real `stilra-wallpaper` app, started with the
//! same config block the compositor sees, so shots show what the owner's desktop shows.
//!
//! A case that needs another backdrop says so with [`Desktop::Own`] and a reason;
//! `check-desktop` fails a source that does so without being listed.

use std::path::{Path, PathBuf};

/// The fixtures folder, read at run time from the checkout this crate was built in.
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tools/fixtures");

/// Which desktop a case runs on.
#[derive(Clone, Copy, Debug, Default)]
pub enum Desktop {
    /// Default config and the standard wallpaper.
    #[default]
    Standard,
    /// No wallpaper client and no standard config: the case's own config is the whole
    /// desktop. The text says why the case cannot use the standard one.
    Own(&'static str),
}

impl Desktop {
    /// The compositor config text for a case that appends `case`.
    pub(crate) fn config(self, case: &str) -> String {
        match self {
            Self::Standard => {
                assert!(
                    !case.contains("wallpaper {"),
                    "journey: the case config has its own wallpaper block; \
                     use Desktop::Own(reason) and list the file in check-desktop's allowlist"
                );
                let template = std::fs::read_to_string(format!("{FIXTURES}/standard-config"))
                    .expect("read the standard config");
                let image = format!("{FIXTURES}/wallpaper.png");
                format!("{}{case}", template.replace("{wallpaper}", &image))
            }
            Self::Own(reason) => {
                assert!(!reason.trim().is_empty(), "Desktop::Own needs a reason");
                case.to_owned()
            }
        }
    }

    pub(crate) fn standard(self) -> bool {
        matches!(self, Self::Standard)
    }
}

/// Where the sibling app binary `name` lives: in the profile folder above the test
/// executable (`<target>/<profile>/<name>`), built by the workspace's flow build.
pub(crate) fn sibling_binary(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("test executable path");
    let found = exe
        .ancestors()
        .skip(1)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file());

    found.unwrap_or_else(|| {
        panic!(
            "journey: {name} is missing beside {exe:?}; build it first (cargo flow-build -p {name})"
        )
    })
}

/// Writes the standard wallpaper block where the wallpaper app reads its config.
pub(crate) fn wallpaper_config(root: &Path) -> PathBuf {
    let path = root.join("standard-wallpaper.conf");
    std::fs::write(&path, Desktop::Standard.config("")).expect("write the standard config");

    path
}
