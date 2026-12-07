use std::path::PathBuf;

use files_ops::{lanes::Priority, loader::Task};

use stilra_desktop::{DesktopEntry, Launch};

use super::{super::App, Custom};

impl App {
    /// Starts a configured action on the item, or on the current folder without one.
    pub(in crate::app) fn run_custom(
        &mut self,
        action: &Custom,
        path: Option<PathBuf>,
        folder: bool,
    ) {
        let folder = folder || path.is_none();
        let path = path.unwrap_or_else(|| self.current().to_owned());
        let (argv, cwd) = action.argv(&path, folder);

        let Some(mut launch) = Launch::from_argv(&argv) else {
            self.report(format!("{} has no command", action.label));
            return;
        };

        launch.command_mut().current_dir(cwd);
        self.launch(launch);
    }

    /// Looks up the text editor off the UI thread, then opens `path` in it.
    pub(in crate::app) fn open_in_editor(&mut self, path: PathBuf) {
        let queued = self.lanes.load(
            self.navigation.generation,
            None,
            Priority::Visible,
            Task::Editor(path, self.settings.editor.clone()),
        );

        if !queued {
            self.report("Application lookup queue is full".to_owned());
        }
    }

    pub(in crate::app) fn editor_loaded(
        &mut self,
        token: u64,
        path: PathBuf,
        editor: Option<Box<DesktopEntry>>,
    ) {
        if token != self.navigation.generation {
            return;
        }

        match editor {
            Some(editor) => self.launch_file(&editor, &path),
            None => self.report("No text editor found".to_owned()),
        }
    }
}
