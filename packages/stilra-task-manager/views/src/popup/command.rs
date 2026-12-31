//! Procfs argv is untrusted and may contain credentials. Read only the open
//! details page, never the process table, action summaries or clipboard.
use crate::metrics::{Key, stat_identity};
use std::{
    fs::{self, File},
    io::{self, Read},
    os::fd::AsRawFd,
    path::Path,
    sync::Arc,
};
use stilra_app::{Completions, Lane};
use stilra_ui::{Text, widgets::DetailList};

/// Each opening of the same process, even on the same page, has a distinct ticket.
pub type Ticket = Arc<Key>;

pub struct Reader {
    lane: Lane<Ticket>,
    busy: bool,
}

impl Reader {
    pub fn new(replies: &Completions<Reply>, font: &str, mono: &str) -> io::Result<Self> {
        let (font, mono) = (font.to_owned(), mono.to_owned());
        let lane = replies.lane("task-command", 1, move |ticket| {
            Reply::load(ticket, &font, &mono)
        })?;
        Ok(Self { lane, busy: false })
    }

    /// Coalesce rapid page switches to the active dialog. One in-flight
    /// read, no backlog of commands from pages the user has left.
    pub fn request(&mut self, app: &mut crate::App) -> bool {
        if !self.busy
            && let Some(ticket) = app.dialog.as_ref().and_then(|d| d.pending_command.clone())
        {
            if self.lane.submit(ticket.clone()).is_err() {
                return Reply::unavailable(ticket).apply(app);
            }
            self.busy = true;
        }
        false
    }

    pub fn receive(&mut self, app: &mut crate::App, reply: Reply) -> bool {
        self.busy = false;
        reply.apply(app)
    }
}

pub struct Reply {
    ticket: Ticket,
    value: String,
    list: DetailList,
}

impl Reply {
    pub fn load(ticket: Ticket, font: &str, mono: &str) -> Self {
        let value = display(read(*ticket));
        // Minimum window width less the dialog margins and inner gutters.
        let list = DetailList::prepare(&value, 480 - 32 - 48, || Text::new(font, mono));
        Self {
            ticket,
            value,
            list,
        }
    }

    pub fn unavailable(ticket: Ticket) -> Self {
        Self {
            ticket,
            value: UNAVAILABLE.into(),
            list: DetailList::default(),
        }
    }

    pub fn apply(self, app: &mut crate::App) -> bool {
        let Some(dialog) = &mut app.dialog else {
            return false;
        };
        if dialog
            .pending_command
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &self.ticket))
            && let Some((_, value)) = dialog.lines.last_mut()
        {
            dialog.pending_command = None;
            *value = self.value;
            dialog.list = Some(self.list);
            return true;
        }
        false
    }
}

const UNAVAILABLE: &str = "Command line unavailable";

// Linux normally caps the full exec argument and environment block at
// three quarters of _STK_LIM (8 MiB). A process can move its arg region.
const LIMIT: usize = 6 * 1024 * 1024;

fn display(result: io::Result<Vec<u8>>) -> String {
    const ESRCH: i32 = 3;
    match result {
        Ok(bytes) if bytes.is_empty() => "No command line".into(),
        Ok(bytes) if bytes.len() > LIMIT => "Command line exceeds 6 MiB".into(),
        Ok(bytes) => format_args(&bytes),
        Err(error)
            if error.kind() == io::ErrorKind::NotFound || error.raw_os_error() == Some(ESRCH) =>
        {
            "Process exited".into()
        }
        Err(_) => UNAVAILABLE.into(),
    }
}

fn read(key: Key) -> io::Result<Vec<u8>> {
    // An open proc directory cannot follow PID reuse between these reads.
    let directory = File::open(format!("/proc/{}", key.pid))?;
    let path = format!("/proc/self/fd/{}", directory.as_raw_fd());
    let path = Path::new(&path);
    verify(path, key)?;
    let bytes = bounded(File::open(path.join("cmdline"))?)?;
    verify(path, key)?;
    Ok(bytes)
}

fn bounded(input: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn verify(path: &Path, key: Key) -> io::Result<()> {
    let stat = fs::read(path.join("stat"))?;
    let (observed, _, state) =
        stat_identity(&String::from_utf8_lossy(&stat)).ok_or(io::ErrorKind::InvalidData)?;
    if observed != key || matches!(state, 'Z' | 'X' | 'x') {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(())
}

// Preserve empty arguments, embedded whitespace and non-UTF-8 bytes.
// This is a display notation, never input to a shell.
fn format_args(bytes: &[u8]) -> String {
    let mut line = String::with_capacity(bytes.len());
    for arg in bytes.strip_suffix(&[0]).unwrap_or(bytes).split(|&b| b == 0) {
        if !line.is_empty() {
            line.push(' ');
        }
        if !arg.is_empty()
            && arg
                .iter()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'\\'))
            && let Ok(word) = str::from_utf8(arg)
        {
            line.push_str(word);
            continue;
        }
        line.push('"');
        for chunk in arg.utf8_chunks() {
            for ch in chunk.valid().chars() {
                if ch == '\'' {
                    line.push(ch);
                } else {
                    line.extend(ch.escape_debug());
                }
            }
            for byte in chunk.invalid() {
                crate::format::write_fmt_infallible(&mut line, format_args!("\\x{byte:02x}"));
            }
        }
        line.push('"');
    }
    line
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn hostile_arguments_keep_boundaries_and_display_only_printable_text() {
        let line = format_args(b"/bin/demo\0a b\0\0\t\n\x1b\0\xff\0\\\"\0\xe2\x80\xae\0");
        assert_eq!(
            line,
            r#"/bin/demo "a b" "" "\t\n\u{1b}" "\xff" "\\\"" "\u{202e}""#
        );
        assert_eq!(format_args("café\0x\0\0".as_bytes()), "\"café\" x \"\"");
        assert_eq!(format_args(b"no-final-nul"), "no-final-nul");
        assert_eq!(format_args(b"\0"), "\"\"");
    }

    #[test]
    fn empty_inaccessible_and_oversize_values_have_distinct_messages() {
        assert_eq!(display(Ok(Vec::new())), "No command line");
        assert_eq!(
            display(Err(io::ErrorKind::PermissionDenied.into())),
            UNAVAILABLE
        );
        let input = bounded(io::repeat(b'x')).unwrap();
        assert_eq!(input.len(), LIMIT + 1);
        assert_eq!(display(Ok(input)), "Command line exceeds 6 MiB");
    }
}
