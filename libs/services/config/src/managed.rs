//! Home Manager supplies defaults; writable files contribute only overrides.

use crate::{block_header, uncomment_color_value};
use std::{io, path::Path};

pub(super) const SOURCE: &str = "config.managed";
pub(super) const LOCAL: &str = "config.local";
pub(super) const LEGACY: &str = "config";
pub(super) const BASELINE: &str = "config.embedded";
const GENERATED: &str = "# Generated defaults. Edit freely.";

pub(super) fn read(
    path: &Path,
    mut read: impl FnMut(&Path) -> io::Result<String>,
) -> io::Result<String> {
    let source = read(path)?;
    let legacy = optional(&path.with_file_name(LEGACY), &mut read)?;
    let local = optional(&path.with_file_name(LOCAL), &mut read)?;

    if legacy.is_empty() && local.is_empty() {
        return Ok(source);
    }

    let mut defaults = Scope::parse(&source)?;
    let mut choices = Scope::parse(&legacy)?;

    if legacy.starts_with(GENERATED) {
        let baseline = optional(&path.with_file_name(BASELINE), &mut read)?;
        choices.remove_defaults(&Scope::parse(&baseline)?);
        // Older generated files explicitly selected Lookapp before Seek shipped.
        choices.remove_defaults(&Scope::parse("launcher = lookapp\n")?);
    }

    defaults.overlay(choices);
    defaults.overlay(Scope::parse(&local)?);
    let mut merged = String::new();
    defaults.render(0, &mut merged);

    Ok(merged)
}

fn optional(path: &Path, read: &mut impl FnMut(&Path) -> io::Result<String>) -> io::Result<String> {
    match read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound && !path.is_symlink() => {
            Ok(String::new())
        }
        result => result,
    }
}

#[derive(Default)]
struct Scope<'a>(Vec<Entry<'a>>);

enum Entry<'a> {
    Setting(&'a str, &'a str),
    Block(&'a str, Scope<'a>),
}

impl Entry<'_> {
    fn matches(&self, other: &Entry<'_>) -> bool {
        match (self, other) {
            (Entry::Setting(key, _), Entry::Setting(other, _)) => key == other,
            (Entry::Block(key, _), Entry::Block(other, _)) => crate::edit::same_header(key, other),
            _ => false,
        }
    }
}

impl<'a> Scope<'a> {
    fn parse(source: &'a str) -> io::Result<Self> {
        let mut lines = source.lines().enumerate();
        Self::read_scope(&mut lines, 0)
    }

    fn read_scope(
        lines: &mut impl Iterator<Item = (usize, &'a str)>,
        depth: usize,
    ) -> io::Result<Self> {
        if depth > 16 {
            return Err(io::Error::other("config blocks are nested too deeply"));
        }

        let mut scope = Self::default();

        while let Some((index, line)) = lines.next() {
            let text = uncomment_color_value(line).trim();

            if text.is_empty() {
                continue;
            }

            if text == "}" && depth != 0 {
                return Ok(scope);
            }

            if let Some(header) = block_header(text) {
                let body = if text.ends_with('}') {
                    Self::default()
                } else {
                    Self::read_scope(lines, depth + 1)?
                };
                scope.0.push(Entry::Block(header.trim(), body));
            } else if let Some((key, value)) = text.split_once('=') {
                scope.0.push(Entry::Setting(key.trim(), value.trim()));
            } else {
                return Err(io::Error::other(format!(
                    "invalid config line {}",
                    index + 1
                )));
            }
        }

        if depth != 0 {
            return Err(io::Error::other("unclosed config block"));
        }

        Ok(scope)
    }

    fn unique_match(&self, entry: &Entry<'_>) -> Option<usize> {
        let mut matches = self
            .0
            .iter()
            .enumerate()
            .filter(|(_, other)| entry.matches(other));
        let (index, _) = matches.next()?;

        matches.next().is_none().then_some(index)
    }

    fn remove_defaults(&mut self, baseline: &Scope<'_>) {
        self.0.retain_mut(|entry| {
            let Some(index) = baseline.unique_match(entry) else {
                return true;
            };

            match (entry, &baseline.0[index]) {
                (Entry::Setting(_, choice), Entry::Setting(_, default)) => choice != default,
                (Entry::Block(_, choices), Entry::Block(_, defaults)) => {
                    choices.remove_defaults(defaults);
                    !choices.0.is_empty()
                }
                _ => unreachable!("entries of different kinds never match"),
            }
        });
    }

    fn overlay(&mut self, overrides: Self) {
        // Keep repeatable entries in order (for example unnamed exclusion rules).
        let matches: Vec<_> = overrides
            .0
            .iter()
            .map(|entry| {
                overrides
                    .unique_match(entry)
                    .and_then(|_| self.unique_match(entry))
            })
            .collect();

        for (entry, index) in overrides.0.into_iter().zip(matches) {
            match index {
                Some(index) => match (&mut self.0[index], entry) {
                    (Entry::Block(_, base), Entry::Block(_, choices)) => base.overlay(choices),
                    (base, entry) => *base = entry,
                },
                None => self.0.push(entry),
            }
        }
    }

    fn render(&self, depth: usize, output: &mut String) {
        use std::fmt::Write as _;
        let indent = depth * 4;

        for entry in &self.0 {
            match entry {
                Entry::Setting(key, value) => {
                    let _ = writeln!(output, "{:indent$}{key} = {value}", "");
                }
                Entry::Block(header, body) => {
                    let _ = writeln!(output, "{:indent$}{header} {{", "");
                    body.render(depth + 1, output);
                    let _ = writeln!(output, "{:indent$}}}", "");
                }
            }
        }
    }
}
