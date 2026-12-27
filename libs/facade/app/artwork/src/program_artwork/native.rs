//! Classify native programs from their headers without changing launch policy.

mod art;
mod elf;
#[cfg(test)]
mod tests;

use super::{Limits, Scope, Tile, allowed};
use std::{
    os::unix::fs::{FileExt, MetadataExt},
    path::Path,
};
use stilra_sys::fs::open_regular;

pub(crate) use art::{Artwork, launcher};

pub fn native_candidate(path: &Path) -> bool {
    if stilra_desktop_entries::is_app_image(path) {
        return false;
    }
    match path.extension() {
        None => true,
        Some(ext) => [
            "bin", "run", "elf", "appimage", "sh", "bash", "zsh", "fish", "py", "pl", "rb",
        ]
        .iter()
        .any(|name| ext.as_encoded_bytes().eq_ignore_ascii_case(name.as_bytes())),
    }
}

pub(crate) struct Program {
    pub description: &'static str,
    pub tile: Option<Tile>,
}

impl Artwork {
    pub(crate) fn program(
        &mut self,
        path: &Path,
        size: (usize, usize),
        limits: Limits,
        explicit: bool,
        cancelled: impl Fn() -> bool,
    ) -> Option<Program> {
        if cancelled() || limits.bytes == 0 {
            return None;
        }
        let file = open_regular(path).ok()?;
        let meta = file.metadata().ok()?;
        let mut bytes = [0u8; 64];
        let count = meta.len().min(64).min(limits.bytes) as usize;
        let header = &mut bytes[..count];
        file.read_exact_at(header, 0).ok()?;
        let elf = elf::Elf::parse(header);
        let app_image = elf.is_some() && matches!(header.get(8..11), Some(b"AI\x01" | b"AI\x02"));
        let description = if app_image {
            "AppImage"
        } else if elf.is_some() {
            "Linux executable"
        } else if meta.mode() & 0o111 != 0 && interpreter(header) {
            "Executable script"
        } else {
            return None;
        };

        // Automatic requests already passed the scope check. Even with remote
        // thumbnails enabled, never search remote executables for embedded art.
        let local = (!explicit && limits.scope == Scope::Local)
            || path.parent().is_some_and(|dir| allowed(dir, Scope::Local));
        let tile = if !local || cancelled() || limits.pixels == 0 {
            None
        } else {
            self.find(path, size, limits).or_else(|| {
                if cancelled() {
                    return None;
                }
                if app_image {
                    let bytes = stilra_desktop_entries::read_app_image_icon(&file, limits.bytes)?;
                    return super::icon(&bytes, size, limits);
                }
                let reader = elf::Reader {
                    file: &file,
                    length: meta.len(),
                    budget: limits.bytes - count as u64,
                    cancelled: &cancelled,
                };
                elf?.icon(header, path, reader, size, limits)
            })
        };
        if cancelled() {
            return None;
        }
        let current = file.metadata().ok()?;
        (meta.len() == current.len()
            && meta.mtime() == current.mtime()
            && meta.mtime_nsec() == current.mtime_nsec())
        .then_some(Program { description, tile })
    }
}

fn interpreter(header: &[u8]) -> bool {
    let Some(line) = header.strip_prefix(b"#!") else {
        return false;
    };
    let word = line
        .split(|c| matches!(c, b'\n' | 0))
        .next()
        .unwrap_or_default()
        .trim_ascii_start()
        .split(u8::is_ascii_whitespace)
        .next()
        .unwrap_or_default();
    word.starts_with(b"/") && word.len() > 1
}
