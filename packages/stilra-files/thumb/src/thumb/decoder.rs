//! Installed video frame extractors, run as argv-only child processes.

use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use stilra_desktop_entries::{exec_words, is_executable};

const TRY_EXECUTABLES: [&str; 2] = ["ffmpegthumbnailer", "ffmpeg"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Decoder {
    /// An installed `*.thumbnailer` entry, as an argv template.
    Entry(Vec<String>),
    FfmpegThumbnailer(PathBuf),
    Ffmpeg {
        program: PathBuf,
        probe: Option<PathBuf>,
    },
}

struct Job<'a> {
    pub input: &'a Path,
    pub output: &'a Path,
    pub size: (usize, usize),
    /// Seconds into the clip, when known.
    pub seek: Option<f64>,
}

impl Decoder {
    pub fn name(&self) -> String {
        match self {
            Self::Entry(argv) => argv[0].clone(),
            Self::FfmpegThumbnailer(_) => "ffmpegthumbnailer".into(),
            Self::Ffmpeg { .. } => "ffmpeg".into(),
        }
    }

    pub fn command(
        &self,
        source: &fs::File,
        output: &Path,
        dimensions: (usize, usize),
        seek: Option<f64>,
    ) -> std::io::Result<Command> {
        let mut command = match self {
            Self::Entry(argv) => Command::new(&argv[0]),
            Self::FfmpegThumbnailer(program) | Self::Ffmpeg { program, .. } => {
                Command::new(program)
            }
        };
        let input = inherited_path(&mut command, source)?;
        let job = Job {
            input: &input,
            output,
            size: dimensions,
            seek,
        };
        let side = job.size.0.max(job.size.1).max(1);

        match self {
            Self::Entry(argv) => {
                command.args(argv[1..].iter().map(|part| substitute(part, &job, side)));
            }
            Self::FfmpegThumbnailer(_) => {
                command
                    .arg("-i")
                    .arg(job.input)
                    .arg("-o")
                    .arg(job.output)
                    .args(["-c", "png", "-s"])
                    .arg(side.to_string())
                    .args(["-t", "10%"]);
            }
            Self::Ffmpeg { .. } => {
                command.args(["-nostdin", "-v", "error", "-y"]);
                if let Some(seek) = job.seek {
                    command.arg("-ss").arg(format!("{seek:.3}"));
                }
                command
                    .arg("-i")
                    .arg(job.input)
                    .args(["-frames:v", "1", "-an", "-sn", "-vf"])
                    .arg(format!(
                        "scale={}:{}:force_original_aspect_ratio=increase",
                        job.size.0, job.size.1
                    ))
                    .args(["-f", "image2", "-c:v", "png"])
                    .arg(job.output);
            }
        }
        Ok(command)
    }

    /// `ffprobe` command printing the duration in seconds, for ffmpeg's seek.
    pub fn probe(&self, source: &fs::File) -> Option<Command> {
        let Self::Ffmpeg {
            probe: Some(probe), ..
        } = self
        else {
            return None;
        };
        let mut command = Command::new(probe);
        let input = inherited_path(&mut command, source).ok()?;
        command
            .args(["-v", "error", "-show_entries", "format=duration"])
            .args(["-of", "default=noprint_wrappers=1:nokey=1"])
            .arg(input);

        Some(command)
    }
}

/// Reopen the checked file with an independent offset in each child.
fn inherited_path(command: &mut Command, source: &fs::File) -> std::io::Result<PathBuf> {
    let fd = stilra_sys::inherit::descriptor(command, source)?;
    Ok(PathBuf::from(format!("/proc/self/fd/{fd}")))
}

fn substitute(part: &str, job: &Job<'_>, side: usize) -> String {
    let mut out = String::new();
    let mut chars = part.chars();

    while let Some(character) = chars.next() {
        if character != '%' {
            out.push(character);
            continue;
        }

        match chars.next() {
            Some('i') => out.push_str(&job.input.to_string_lossy()),
            Some('u') => out.push_str(&super::shared::uri(job.input).unwrap_or_default()),
            Some('o') => out.push_str(&job.output.to_string_lossy()),
            Some('s') => {
                _ = write!(out, "{side}");
            }
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }

    out
}

/// Everything found on this machine. Resolved once per session.
pub(super) struct Decoders {
    entries: Vec<(Vec<String>, Vec<String>)>,
    fallbacks: Vec<Decoder>,
}

impl Decoders {
    /// `data` is searched in order, so an earlier entry shadows a later file of the same name.
    pub fn discover(data: &[PathBuf], path: &[PathBuf]) -> Self {
        let mut seen = Vec::new();
        let mut entries = Vec::new();

        for directory in data {
            let Ok(listing) = fs::read_dir(directory.join("thumbnailers")) else {
                continue;
            };

            let mut files: Vec<_> = listing.flatten().map(|item| item.path()).collect();
            files.sort();

            for file in files {
                let Some(name) = file.file_name() else {
                    continue;
                };

                if file
                    .extension()
                    .is_none_or(|extension| extension != "thumbnailer")
                    // perf-ok: small bounded `seen`; linear scan beats building an index
                    || seen.iter().any(|known| known == name)
                {
                    continue;
                }

                seen.push(name.to_owned());

                if let Some(entry) = fs::read_to_string(&file)
                    .ok()
                    .and_then(|text| parse_entry(&text, path))
                {
                    entries.push(entry);
                }
            }
        }

        let find = |program: &str| which(program, path);
        let mut fallbacks = Vec::new();

        for program in TRY_EXECUTABLES {
            let Some(found) = find(program) else {
                continue;
            };

            fallbacks.push(if program == "ffmpeg" {
                Decoder::Ffmpeg {
                    program: found,
                    probe: find("ffprobe"),
                }
            } else {
                Decoder::FfmpegThumbnailer(found)
            });
        }

        Self { entries, fallbacks }
    }

    pub fn installed() -> Self {
        let mut data: Vec<_> = stilra_os_api::xdg::data_home().into_iter().collect();
        data.extend(stilra_os_api::xdg::data_dirs());
        let path = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
            .unwrap_or_default();

        Self::discover(&data, &path)
    }

    /// Thumbnailer entries for `mime`, then the generic fallbacks.
    pub fn chain(&self, mime: &str) -> Vec<Decoder> {
        self.entries
            .iter()
            .filter(|(mimes, _)| mimes.iter().any(|candidate| candidate == mime))
            .map(|(_, argv)| Decoder::Entry(argv.clone()))
            .chain(self.fallbacks.iter().cloned())
            .collect()
    }
}

fn parse_entry(text: &str, path: &[PathBuf]) -> Option<(Vec<String>, Vec<String>)> {
    let mut in_entry = false;
    let (mut exec, mut try_exec, mut mimes) = (None, None, Vec::new());

    for line in text.lines().map(str::trim) {
        if let Some(group) = line.strip_prefix('[') {
            in_entry = group.trim_end_matches(']') == "Thumbnailer Entry";
        } else if in_entry && let Some((key, value)) = line.split_once('=') {
            match key.trim() {
                "Exec" => exec = Some(value.trim().to_owned()),
                "TryExec" => try_exec = Some(value.trim().to_owned()),
                "MimeType" => {
                    mimes = value
                        .split(';')
                        .filter(|mime| !mime.is_empty())
                        .map(str::to_owned)
                        .collect()
                }
                _ => {}
            }
        }
    }

    let argv = exec_words(&exec?)?;
    let program = which(&argv[0], path)?;

    if try_exec.is_some_and(|program| which(&program, path).is_none()) {
        return None;
    }

    let mut argv = argv;
    argv[0] = program.to_string_lossy().into_owned();

    Some((mimes, argv))
}

fn which(program: &str, path: &[PathBuf]) -> Option<PathBuf> {
    if program.contains('/') {
        return (Path::new(program).is_absolute() && is_executable(Path::new(program)))
            .then(|| PathBuf::from(program));
    }

    stilra_sys::fs::find_executable(program, path)
}

#[cfg(test)]
mod tests;
