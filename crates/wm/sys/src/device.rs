//! Sysfs device discovery. For hotplug, watch /dev/dri and /dev/input with inotify and rescan.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Card {
    pub node: PathBuf,
    pub connectors: Vec<String>,
}

#[derive(Debug)]
pub struct Input {
    pub keyboard: bool,
    pub relative_pointer: bool,
    pub node: PathBuf,
    pub name: String,
}

fn numbered(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

fn entries(path: &str) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(path)? {
        if let Ok(name) = entry?.file_name().into_string() {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

pub fn cards() -> io::Result<Vec<Card>> {
    let names = entries("/sys/class/drm")?;
    Ok(names
        .iter()
        .filter(|n| numbered(n, "card"))
        .map(|n| {
            let prefix = format!("{n}-");
            Card {
                node: Path::new("/dev/dri").join(n),
                connectors: names
                    .iter()
                    .filter_map(|s| s.strip_prefix(&prefix).map(str::to_owned))
                    .collect(),
            }
        })
        .collect())
}

pub fn inputs() -> io::Result<Vec<Input>> {
    let mut inputs = Vec::new();
    for n in entries("/sys/class/input")?
        .into_iter()
        .filter(|n| numbered(n, "event"))
    {
        let read = || -> io::Result<Input> {
            let name =
                fs::read_to_string(Path::new("/sys/class/input").join(&n).join("device/name"))?;
            let caps = Path::new("/sys/class/input")
                .join(&n)
                .join("device/capabilities");
            let low_word = |name: &str| -> io::Result<u64> {
                let text = fs::read_to_string(caps.join(name))?;
                u64::from_str_radix(text.split_whitespace().next_back().unwrap_or("0"), 16)
                    .map_err(io::Error::other)
            };
            Ok(Input {
                keyboard: low_word("key")? & (1 << 30) != 0,
                relative_pointer: low_word("rel")? & 3 == 3,
                node: Path::new("/dev/input").join(&n),
                name: name.trim_end().into(),
            })
        };
        match read() {
            Ok(input) => inputs.push(input),
            Err(e) => eprintln!("skipping /dev/input/{n}: {e}"),
        }
    }
    Ok(inputs)
}

pub(crate) fn check_node(file: &fs::File, major: u64) -> io::Result<()> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let meta = file.metadata()?;
    let dev = meta.rdev();
    let actual = ((dev >> 8) & 0xfff) | ((dev >> 32) & 0xfffff000);
    if meta.file_type().is_char_device() && actual == major {
        Ok(())
    } else {
        Err(io::Error::other("unexpected device type"))
    }
}

pub mod vt;
