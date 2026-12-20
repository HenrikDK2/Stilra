//! Session notification history and the native server/client protocol.
#![forbid(unsafe_code)]

mod client;
mod expiry;
mod image;
mod notifications;
mod peers;
mod server;
mod sound;

pub use client::Client;
pub use expiry::Sticky;
pub use image::Image;
pub use notifications::{Action, NAME, Notification, Notifications};
pub use peers::{Peer, Peers};
pub use server::{Claim, Server};
pub use sound::Sound;
use std::ops::Range;

use stilra_dbus::{Type, Value};

/// Private bus name for the history control interface: sandboxed apps hold talk access to the
/// public notification name only, so history is never served there.
const HISTORY_NAME: &str = "org.stilra.Notifications";
const HISTORY_INTERFACE: &str = "org.stilra.Notifications";
const HISTORY_PATH: &str = "/org/stilra/Notifications";

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Notifications,
    Popup,
    Deliver(u32),
}

/// Desktop policy. App lists use exact, case-sensitive desktop entries or app names.
#[derive(Clone)]
pub struct Policy {
    /// Normal-urgency timeout; the `timeout-ms` setting is an alias.
    pub timeout_ms: i32,
    pub timeout_low: i32,
    pub timeout_critical: i32,
    pub sticky: Sticky,
    pub honor_exact: bool,
    pub sound: bool,
    pub inline_reply: bool,
    pub exclude: Vec<String>,
    pub mute: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            timeout_ms: 6000,
            timeout_low: 3000,
            timeout_critical: 0,
            sticky: Sticky::Critical,
            honor_exact: false,
            sound: false,
            inline_reply: true,
            exclude: vec![],
            mute: vec![],
        }
    }
}

fn strings(values: &[&str]) -> Value {
    Value::Array(
        Type::Basic('s'),
        values.iter().map(|s| Value::String((*s).into())).collect(),
    )
}

fn bounded(text: &str, bytes: usize) -> String {
    text[..text.floor_char_boundary(text.len().min(bytes))].into()
}

fn local_path(value: &str) -> Option<std::path::PathBuf> {
    if value.len() > 4096 {
        return None;
    }

    if value.starts_with('/') {
        return Some(value.into());
    }

    stilra_os::file_uri::decode(value)
}

/// Styling for a safe span of the decoded body text.
#[derive(Debug)]
pub struct BodySpan {
    pub range: Range<usize>,
    pub bold: bool,
    pub underline: bool,
}

fn formatted_body(body: &str) -> (String, Vec<BodySpan>) {
    let body = &body[..body.floor_char_boundary(body.len().min(4096))];
    let mut result = String::new();
    let mut rest = body;
    let mut spans = Vec::new();
    let (mut bold, mut underline) = (0u16, 0u16);
    let mut start = 0;

    while let Some(character) = rest.chars().next() {
        if character == '<'
            && let Some((tag, tail)) = rest.split_once('>')
            && matches!(
                tag.as_bytes().get(1),
                Some(b'/' | b'a'..=b'z' | b'A'..=b'Z')
            )
        {
            if matches!(tag, "<b" | "</b" | "<u" | "</u") {
                if result.len() > start && (bold > 0 || underline > 0) {
                    spans.push(BodySpan {
                        range: start..result.len(),
                        bold: bold > 0,
                        underline: underline > 0,
                    });
                }

                match tag {
                    "<b" => bold += 1,
                    "</b" => bold = bold.saturating_sub(1),
                    "<u" => underline += 1,
                    _ => underline = underline.saturating_sub(1),
                }

                start = result.len();
            }

            if matches!(tag, "<br" | "<br/" | "<br /") {
                result.push('\n');
            }

            rest = tail;
            continue;
        }

        if character == '&' {
            let entity = [
                ("&amp;", '&'),
                ("&lt;", '<'),
                ("&gt;", '>'),
                ("&quot;", '"'),
                ("&apos;", '\''),
            ];

            if let Some((escaped, decoded)) =
                entity.iter().find(|(escaped, _)| rest.starts_with(escaped))
            {
                result.push(*decoded);
                rest = &rest[escaped.len()..];
                continue;
            }
        }

        if !character.is_control() || matches!(character, '\n' | '\t') {
            result.push(character);
        }

        rest = &rest[character.len_utf8()..];
    }

    if result.len() > start && (bold > 0 || underline > 0) {
        spans.push(BodySpan {
            range: start..result.len(),
            bold: bold > 0,
            underline: underline > 0,
        });
    }

    (result, spans)
}
