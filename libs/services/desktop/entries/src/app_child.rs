use std::{
    io,
    process::{Child, Command, ExitStatus},
};

/// A launched application. A successful wait records its exit once.
///
/// ```no_run
/// let mut child = stilra_desktop_entries::Launch::new("editor").spawn()?;
/// if let Some(status) = child.try_wait()? {
///     println!("{status}");
/// }
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct AppChild {
    child: Child,
    command: Option<String>,
}

impl AppChild {
    pub(super) fn new(child: Child, command: &Command) -> Self {
        let command = stilra_log::initialized().then(|| {
            let argv: Vec<_> = std::iter::once(command.get_program())
                .chain(command.get_args())
                .collect();
            format!("{argv:?}")
        });

        Self { child, command }
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;

        if let Some(status) = status {
            self.exited(status);
        }

        Ok(status)
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        let status = self.child.wait()?;
        self.exited(status);

        Ok(status)
    }

    fn exited(&mut self, status: ExitStatus) {
        if let Some(command) = self.command.take() {
            stilra_log::info!(
                "launch",
                command = command,
                child_pid = self.id(),
                "{status}"
            );
        }
    }
}
