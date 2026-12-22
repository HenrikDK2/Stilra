//! The X resources of the display: one string that users extend with `xrdb`.

use super::*;
use stilra_x11::PropertyRange;

const ATOM_RESOURCE_MANAGER: u32 = 23;
const ATOM_STRING: u32 = 31;
/// The string has to fit into one request again.
const LIMIT: usize = 240 * 1024;

const DPI: &str = "Xft.dpi";
const CURSOR_THEME: &str = "Xcursor.theme";
const CURSOR_SIZE: &str = "Xcursor.size";

/// Our lines, for toolkits that read no XSETTINGS and for Xcursor.
pub(super) fn ours(dpi: u32, theme: &str, cursor_size: u32) -> String {
    format!("{DPI}:\t{dpi}\n{CURSOR_THEME}:\t{theme}\n{CURSOR_SIZE}:\t{cursor_size}\n")
}

/// `existing` with `ours` in place of the same resources; every other line stays as it is.
fn merged(existing: &[u8], ours: &str) -> Vec<u8> {
    let mut merged = Vec::with_capacity(existing.len() + ours.len() + 1);
    let mut rest = existing;

    while !rest.is_empty() {
        let (entry, next) = rest.split_at(entry_length(rest));
        rest = next;
        let key = entry.split(|&byte| byte == b':').next().unwrap_or(entry);
        let key = key.trim_ascii();

        if ![DPI, CURSOR_THEME, CURSOR_SIZE]
            .iter()
            .any(|ours| ours.as_bytes() == key)
        {
            merged.extend(entry);
        }
    }

    if merged.last().is_some_and(|&byte| byte != b'\n') {
        merged.push(b'\n');
    }

    merged.extend(ours.as_bytes());
    merged
}

/// Length of the first entry: a line, and the next one while a backslash continues it.
fn entry_length(text: &[u8]) -> usize {
    let mut length = 0;

    for line in text.split_inclusive(|&byte| byte == b'\n') {
        length += line.len();
        let body = line.strip_suffix(b"\n").unwrap_or(line);
        let backslashes = body.iter().rev().take_while(|&&byte| byte == b'\\').count();

        if backslashes % 2 == 0 {
            break;
        }
    }

    length
}

/// The display's resources with `ours` in them; `None` when they are too long to send back.
pub(super) fn updated(reply: &stilra_x11::Reply<'_>, ours: &str) -> io::Result<Option<Vec<u8>>> {
    let property = reply.property()?;

    if property.remaining > 0 || property.data.len() + ours.len() >= LIMIT {
        stilra_log::warn!("xwayland", "X resources too long to update their scale");
        return Ok(None);
    }

    Ok(Some(merged(property.data, ours)))
}

impl Manager {
    /// Publishes `ours`. The first time nobody else can have written the string, and clients
    /// that connect next must find it; later it is read first.
    pub(super) fn publish_resources(&mut self, ours: String, first: bool) -> io::Result<()> {
        if first {
            return self.write_resources(ours.as_bytes());
        }

        self.resources = ours;
        let range = PropertyRange::new(0, LIMIT as u32 / 4);
        let sequence = self
            .conn
            .get_property(self.root, ATOM_RESOURCE_MANAGER, 0, range, false)?;
        self.replies.insert(sequence, Reply::Resources);

        Ok(())
    }

    pub(super) fn write_resources(&mut self, text: &[u8]) -> io::Result<()> {
        self.conn
            .change_property(self.root, ATOM_RESOURCE_MANAGER, ATOM_STRING, 8, text)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_resources_change() {
        let first = ours(96, "Sunity-cursors", 24);
        assert_eq!(merged(b"", &first), first.as_bytes());

        let user = "! Xft.dpi: a comment\nXTerm*background:\tblack\nXft.dpi :\t144\n\
                    URxvt.keysym:\tone\\\nXft.dpi: part of it\nXcursor.size:\t9\\\n9\nXft.dpiX:\t1";
        let expected = "! Xft.dpi: a comment\nXTerm*background:\tblack\n\
                        URxvt.keysym:\tone\\\nXft.dpi: part of it\nXft.dpiX:\t1\n";
        let next = ours(192, "Sunity-cursors", 48);
        let merged = merged(user.as_bytes(), &next);
        assert_eq!(
            String::from_utf8(merged).unwrap(),
            format!("{expected}{next}")
        );
    }
}
