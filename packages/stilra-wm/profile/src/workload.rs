//! The optional one-line workload description asked for when a capture stops: a prompt on a
//! terminal, a small input dialog otherwise. Skipping it keeps the capture as it was.

use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Longest description kept, in characters.
const MAX_CHARS: usize = 200;
/// How long a dialog may stay open before the capture goes on without it.
const DIALOG_WAIT: Duration = Duration::from_secs(60);
const QUESTION: &str = "What was the workload? (optional, one line)";

/// One trimmed line of at most [`MAX_CHARS`] characters; `None` when nothing is left.
pub fn clean(text: &str) -> Option<String> {
    let line: String = text
        .split(['\n', '\r'])
        .map(str::trim)
        .find(|part| !part.is_empty())?
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_CHARS)
        .collect();

    let line = line.trim();

    (!line.is_empty()).then(|| line.to_owned())
}

fn disabled() -> bool {
    std::env::var_os("STILRA_PROFILE_NO_PROMPT").is_some_and(|value| !value.is_empty())
}

/// Ask on the terminal when there is one (`terminal`), else through a dialog when a desktop
/// session exists. `None` when skipped, unanswered or unavailable.
pub fn ask(terminal: bool) -> Option<String> {
    if disabled() {
        return None;
    }

    let interactive = io::stdin().is_terminal() && io::stderr().is_terminal();

    if terminal && interactive {
        let mut stderr = io::stderr();
        let mut line = String::new();
        if let Err(error) = write!(stderr, "{QUESTION}\nworkload> ")
            .and_then(|()| stderr.flush())
            .and_then(|()| io::stdin().lock().read_line(&mut line))
        {
            eprintln!("workload prompt failed: {error}");
            return None;
        }

        return clean(&line);
    }

    dialog()
}

/// `zenity` or `kdialog`, whichever exists; a missing tool, a cancel or a timeout skips.
fn dialog() -> Option<String> {
    std::env::var_os("WAYLAND_DISPLAY")?;
    let tools: [(&str, &[&str]); 2] = [
        (
            "zenity",
            &["--entry", "--title=Stilra profile", "--text", QUESTION],
        ),
        (
            "kdialog",
            &["--title", "Stilra profile", "--inputbox", QUESTION],
        ),
    ];

    first_available(tools, |(program, args)| {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let deadline = stilra_sys::time::instant() + DIALOG_WAIT;

        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }

            if stilra_sys::time::instant() >= deadline {
                child.kill()?;
                child.wait()?;
                return Ok(None);
            }

            crate::host::pause(Duration::from_millis(100));
        };

        let mut text = String::new();
        let pipe = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("missing prompt pipe"))?;
        stilra_sys::inherit::nonblocking(&pipe)?;
        pipe.take(8192).read_to_string(&mut text)?;

        Ok(status.success().then(|| clean(&text)).flatten())
    })
}

fn first_available<T>(
    tools: impl IntoIterator<Item = T>,
    mut run: impl FnMut(T) -> io::Result<Option<String>>,
) -> Option<String> {
    for tool in tools {
        match run(tool) {
            Ok(answer) => return answer,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                eprintln!("workload prompt failed: {error}");
                return None;
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::clean;

    #[test]
    fn answers_become_one_bounded_line() {
        assert_eq!(clean("  open 20 tabs \n"), Some("open 20 tabs".into()));
        assert_eq!(clean("\n\nsecond line\nthird"), Some("second line".into()));
        assert_eq!(clean("   \n"), None);
        assert_eq!(clean(""), None);
        assert_eq!(clean(&"x".repeat(500)).unwrap().chars().count(), 200);
        assert_eq!(clean("a\u{7}b"), Some("ab".into()));
    }
}

#[test]
fn only_missing_prompts_fall_through() {
    for kind in [
        None,
        Some(io::ErrorKind::TimedOut),
        Some(io::ErrorKind::NotFound),
    ] {
        let mut calls = 0;
        let answer = first_available(["a", "b"], |_| {
            calls += 1;
            if calls == 1 {
                match kind {
                    None => Ok(None),
                    Some(kind) => Err(kind.into()),
                }
            } else {
                Ok(Some("second".into()))
            }
        });
        assert_eq!(answer.is_some(), kind == Some(io::ErrorKind::NotFound));
    }
}
