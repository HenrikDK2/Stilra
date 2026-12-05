//! Streaming `index.theme` reader: only the keys icon lookup needs, no per-key allocation.

use std::collections::HashMap;

/// Keys of one directory section.
#[derive(Default)]
pub struct Entry<'a> {
    pub size: Option<u32>,
    pub kind: Option<&'a str>,
    pub context: Option<&'a str>,
    pub scale: Option<u32>,
    pub min_size: Option<u32>,
    pub max_size: Option<u32>,
    pub threshold: Option<u32>,
}

/// The `[Icon Theme]` list keys and every other section, by name.
#[derive(Default)]
pub struct Index<'a> {
    pub directories: &'a str,
    pub scaled_directories: &'a str,
    pub inherits: &'a str,
    pub entries: HashMap<&'a str, Entry<'a>>,
}

const HEADER: &str = "Icon Theme";

/// `None` when the file has no `[Icon Theme]` section.
pub fn parse(text: &str) -> Option<Index<'_>> {
    let mut index = Index::default();
    let mut has_header = false;
    let mut section = None;

    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            has_header |= name == HEADER;
            section = Some(name);

            continue;
        }

        let (Some(name), Some((key, value))) = (section, line.split_once('=')) else {
            continue;
        };

        let (key, value) = (key.trim(), value.trim());

        if name == HEADER {
            match key {
                "Directories" => index.directories = value,
                "ScaledDirectories" => index.scaled_directories = value,
                "Inherits" => index.inherits = value,
                _ => {}
            }

            continue;
        }

        let entry = index.entries.entry(name).or_default();
        let number = value.parse().ok();

        match key {
            "Size" => entry.size = number,
            "Type" => entry.kind = Some(value),
            "Context" => entry.context = Some(value),
            "Scale" => entry.scale = number,
            "MinSize" => entry.min_size = number,
            "MaxSize" => entry.max_size = number,
            "Threshold" => entry.threshold = number,
            _ => {}
        }
    }

    has_header.then_some(index)
}
