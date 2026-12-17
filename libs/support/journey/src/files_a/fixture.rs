use super::{CONSUMED, THEME, viewer_path};
use crate::Journey;
use std::path::{Path, PathBuf};
use stilra_wm_control::Compositor;

/// Launch a private Files window with independent appearance, motion and image handling.
///
/// ```ignore
/// let files = FilesFixture::system(env!("CARGO_BIN_EXE_stilra-files")).launch(journey, &folder);
/// files.replace_settings("animations = off\nfiles {\n translucent = no\n}\n");
/// ```
pub struct FilesFixture<'a> {
    exe: &'a str,
    extra: &'a str,
    theme: &'static str,
    animated: bool,
    viewer: bool,
}

/// The child and its writable settings file in this journey's private home.
pub struct RunningFiles {
    pub app: usize,
    config: PathBuf,
}

impl RunningFiles {
    /// Replace the entire config. The case owns any wait for reload or repaint.
    pub fn replace_settings(&self, source: &str) {
        std::fs::write(&self.config, source).expect("replace Files settings");
    }
}

impl<'a> FilesFixture<'a> {
    /// System palette, motion off and no installed viewer.
    pub fn system(exe: &'a str) -> Self {
        Self {
            exe,
            extra: "",
            theme: "",
            animated: false,
            viewer: false,
        }
    }

    /// The distinctive journey palette used for pixel checks.
    pub fn themed(exe: &'a str) -> Self {
        Self {
            theme: THEME,
            ..Self::system(exe)
        }
    }

    /// Extra config before the optional fixture palette.
    pub fn settings(mut self, extra: &'a str) -> Self {
        self.extra = extra;
        self
    }

    /// Let Files run its own animations.
    pub fn animated(mut self) -> Self {
        self.animated = true;
        self
    }

    /// Install the Image Viewer handler and its executable in the private home.
    pub fn with_viewer(mut self) -> Self {
        self.viewer = true;
        self
    }

    fn source(&self) -> String {
        let motion = if self.animated {
            ""
        } else {
            "animations = off\n"
        };
        format!("{motion}{}{}", self.extra, self.theme)
    }

    fn environment<'b>(&self, path: Option<&'b str>) -> Vec<(&'static str, &'b str)> {
        let motion = if self.animated { "on" } else { "off" };
        let mut env = vec![("WM_FILES_TRACE", "1"), ("WM_TEST_ANIMATIONS", motion)];
        if let Some(path) = path {
            env.push(("PATH", path));
        }
        env
    }

    /// Wait for the Files surface. Directory readiness remains a separate condition.
    pub fn launch<C: Compositor>(self, journey: &mut Journey<C>, folder: &Path) -> RunningFiles {
        CONSUMED.set((0, 0));
        let config = journey.home().join("files-journey.conf");
        std::fs::write(&config, self.source()).expect("Files config");
        let args = [
            "--config",
            config.to_str().expect("utf-8"),
            folder.to_str().expect("utf-8"),
        ];
        let path = self.viewer.then(|| viewer_path(journey));
        let app = journey.launch_env(self.exe, &args, &self.environment(path.as_deref()));
        journey.until("Files to map its window", |journey| {
            journey
                .windows()
                .iter()
                .any(|window| window.app_id.as_deref() == Some("files"))
        });
        RunningFiles { app, config }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_default_and_legacy_palette_keep_their_settings() {
        let system = FilesFixture::system("files");
        assert_eq!(system.source(), "animations = off\n");
        assert_eq!(
            system.environment(None),
            [("WM_FILES_TRACE", "1"), ("WM_TEST_ANIMATIONS", "off")]
        );
        assert!(!system.viewer);
        let themed = FilesFixture::themed("files").settings("test\n");
        assert_eq!(themed.source(), format!("animations = off\ntest\n{THEME}"));
        let legacy = themed.animated().with_viewer();
        assert_eq!(legacy.source(), format!("test\n{THEME}"));
        assert!(legacy.viewer);
        assert_eq!(
            legacy.environment(Some("bin")),
            [
                ("WM_FILES_TRACE", "1"),
                ("WM_TEST_ANIMATIONS", "on"),
                ("PATH", "bin")
            ]
        );
    }

    #[test]
    fn viewer_and_motion_are_independent() {
        let animated = FilesFixture::system("files").animated();
        assert!(!animated.viewer);
        assert_eq!(animated.source(), "");
        let viewer = FilesFixture::system("files").with_viewer();
        assert!(viewer.viewer);
        assert_eq!(viewer.source(), "animations = off\n");
    }
}
