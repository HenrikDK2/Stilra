use std::{io, path::PathBuf};

use stilra_desktop_picker::file_picker::{DirectoryAction, PickerOutcome, PickerRequest};

use super::{Command, Editor, toolbar::OptionsMenu};

#[derive(Clone, Copy)]
pub(super) enum Intent {
    Remember,
    SaveAs,
}

struct Job {
    files: PathBuf,
    folder: PathBuf,
    intent: Intent,
}

pub(super) enum Reply {
    Unavailable,
    Finished(io::Result<PickerOutcome>),
}

impl Editor {
    pub(super) fn open_destination(&mut self, intent: Intent) -> io::Result<()> {
        let Some(files) = self.files.clone() else {
            return Ok(());
        };

        if !self.lifecycle.start_destination(intent) {
            return Ok(());
        }

        let submitted = self
            .destinations
            .lane("screenshot-destination", 1, pick)
            .and_then(|worker| {
                worker
                    .submit(Job {
                        files,
                        folder: self.folder.clone(),
                        intent,
                    })
                    .map_err(|_| io::Error::other("Screenshot destination worker stopped"))
            });

        if let Err(error) = submitted {
            self.lifecycle.destination_failed();
            return Err(error);
        }

        self.pointer = None;
        self.press_route = Default::default();
        self.pointer_feedback = Default::default();
        self.displays.hide();

        Ok(())
    }

    pub(super) fn destination_reply(&mut self, reply: Reply) {
        let Some((intent, reply)) = self.lifecycle.destination_reply(reply) else {
            return;
        };

        match reply {
            Reply::Unavailable => {
                self.files = None;
                self.focus = None;
            }
            Reply::Finished(result) => match result.and_then(selected_folder) {
                Ok(Some(path)) => match intent {
                    Intent::Remember => {
                        self.folder = path;
                        self.controls.options = OptionsMenu::Closed;
                        self.focus = None;
                    }
                    Intent::SaveAs => self.lifecycle.queue(Command::Save(path)),
                },
                Ok(None) => {}
                Err(error) => {
                    let folder = self.folder.clone();
                    self.action_failed("open-folder", Some(&folder), &crate::Error::Io(error));
                }
            },
        }

        self.change();
    }
}

fn pick(job: Job) -> Reply {
    let initial = job
        .folder
        .ancestors()
        .find(|path| path.is_dir())
        .unwrap_or(&job.folder);

    let action = match job.intent {
        Intent::Remember => DirectoryAction::SelectFolder,
        Intent::SaveAs => DirectoryAction::SaveHere,
    };

    match PickerRequest::directory(initial, action).spawn_with(&job.files) {
        Ok(pending) => Reply::Finished(pending.wait()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Reply::Unavailable,
        Err(error) => Reply::Finished(Err(error)),
    }
}

fn selected_folder(outcome: PickerOutcome) -> io::Result<Option<PathBuf>> {
    match outcome {
        PickerOutcome::Cancelled => Ok(None),
        PickerOutcome::Selected(mut paths) if paths.len() == 1 => Ok(paths.pop()),
        PickerOutcome::Selected(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Files did not return one destination folder",
        )),
    }
}
