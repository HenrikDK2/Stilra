use super::{Command, Path, PendingPicker, PickerRequest, Reply, UnixStream, io, portal};
use std::{os::fd::OwnedFd, process::Stdio};

impl PickerRequest {
    pub fn spawn(&self) -> io::Result<PendingPicker> {
        let files = crate::executable("stilra-files")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Files is unavailable"))?;
        self.spawn_with(&files)
    }

    pub fn spawn_with(&self, executable: &Path) -> io::Result<PendingPicker> {
        self.spawn_inner(executable, false)
    }

    pub(super) fn spawn_inner(&self, executable: &Path, portal: bool) -> io::Result<PendingPicker> {
        let mut command = Command::new(executable);
        command.env_remove(portal::REPLY_ENV);

        if portal {
            command.env(portal::REPLY_ENV, "1");
        }

        command
            .args([Self::COMMAND, self.mode.argument()])
            .arg(&self.initial)
            .arg(&self.name)
            .arg(self.filter.to_string());
        for kind in &self.types {
            command.arg(&kind.label);

            for rules in [&kind.extensions, &kind.patterns, &kind.mimes] {
                command.arg(rules.len().to_string()).args(rules);
            }
        }

        PendingPicker::launch(command, if portal { Reply::Portal } else { Reply::Native })
    }
}

impl PendingPicker {
    pub(super) fn launch(mut command: Command, format: Reply) -> io::Result<Self> {
        let (reader, writer) = UnixStream::pair()?;
        reader.set_nonblocking(true)?;
        command.stdin(Stdio::null()).stdout(OwnedFd::from(writer));
        stilra_sys::event::restore_signals_in_child(&mut command);

        Ok(PendingPicker {
            child: Some(command.spawn()?),
            reader,
            buffer: Vec::new(),
            filter: None,
            format,
        })
    }
}
