use std::io::{self, BufRead, BufReader};
use std::ops::{Deref, DerefMut};
use std::process::{Child, Command, Stdio};

/// A child process that is killed and reaped when dropped, so a failing test
/// never leaks it.
///
/// Dereferences to [`Child`].
///
/// ```
/// use stilra_test::KillOnDrop;
/// use std::process::Command;
///
/// let child = KillOnDrop::spawn(Command::new("sleep").arg("60")).unwrap();
/// let id = child.id();
/// drop(child); // killed and reaped here
/// # let _ = id;
/// ```
pub struct KillOnDrop(Child);

impl KillOnDrop {
    /// Spawns `command` with its output untouched.
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        command.spawn().map(Self)
    }

    /// Spawns `command` with piped stdout and returns the first line it prints.
    ///
    /// Daemons print an address or display number once ready; this blocks
    /// until that event instead of sleeping. The pipe closes afterwards, so
    /// use it only for processes that print the line once.
    ///
    /// ```text
    /// use stilra_test::KillOnDrop;
    /// use std::process::Command;
    ///
    /// let (_child, line) =
    ///     KillOnDrop::spawn_ready(Command::new("echo").arg("ready")).unwrap();
    /// assert_eq!(line, "ready");
    /// ```
    pub fn spawn_ready(command: &mut Command) -> io::Result<(Self, String)> {
        let mut child = Self::spawn(command.stdout(Stdio::piped()))?;
        let stdout = child.0.stdout.take().unwrap();
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line)?;

        if line.trim().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "child produced no readiness line",
            ));
        }
        Ok((child, line.trim_end().to_owned()))
    }
}

impl Deref for KillOnDrop {
    type Target = Child;

    fn deref(&self) -> &Child {
        &self.0
    }
}

impl DerefMut for KillOnDrop {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn readiness_requires_nonempty_output() {
    for command in ["exit 0", "printf '  \n'"] {
        assert!(KillOnDrop::spawn_ready(Command::new("sh").args(["-c", command])).is_err());
    }

    assert_eq!(
        KillOnDrop::spawn_ready(Command::new("echo").arg("ready"))
            .unwrap()
            .1,
        "ready"
    );
}
