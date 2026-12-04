use super::Result;
use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

pub struct Options {
    path: Option<PathBuf>,
    dry: bool,
}

impl Options {
    pub fn parse() -> Result<Self> {
        let mut args = env::args_os().skip(1);
        let mut path = None;
        let mut dry = false;

        while let Some(arg) = args.next() {
            if arg == "--dry-run" {
                dry = true;
            } else if arg == "--config" {
                path = Some(args.next().ok_or("--config needs a path")?.into());
            } else {
                return Err("usage: wm-calibrate [--config FILE] [--dry-run]".into());
            }
        }

        Ok(Self { path, dry })
    }

    pub fn finish(self, values: [i32; 3]) -> Result<()> {
        let fields = [
            ("reference-white", values[0].to_string()),
            ("peak", values[1].to_string()),
            ("min", format!("{:.3}", values[2] as f64 / 1000.)),
        ];

        if self.dry {
            print!("{}", edit("", &fields)?);
            return Ok(());
        }

        let path = self
            .path
            .or_else(|| {
                env::var_os("XDG_CONFIG_HOME")
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
                    .map(|p| p.join("wm/config"))
            })
            .ok_or("no config directory")?;
        let path = match fs::canonicalize(&path) {
            Ok(p) => p,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => path,
            Err(e) => return Err(e.into()),
        };

        let src = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.into()),
        };

        let updated = edit(&src, &fields)?;

        if updated != src {
            replace(&path, &updated)?;
        }

        Ok(())
    }
}

fn replace(path: &Path, text: &str) -> io::Result<()> {
    let parent = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".wm-calibrate-{}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| {
        if let Ok(meta) = path.metadata() {
            file.set_permissions(meta.permissions())?;
        }

        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();

    if result.is_err() {
        let _ = fs::remove_file(temp);
    }

    result
}

fn edit(src: &str, fields: &[(&str, String); 3]) -> Result<String> {
    let nl = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::new();
    let mut seen = [false; 3];
    let mut inside = false;
    let mut found = false;
    let missing = |out: &mut String, seen: [bool; 3]| {
        for ((key, value), seen) in fields.iter().zip(seen) {
            if !seen {
                out.push_str(&format!("    {key} = {value}{nl}"));
            }
        }
    };

    for line in src.split_inclusive('\n') {
        let code = line
            .trim_end_matches(['\r', '\n'])
            .split('#')
            .next()
            .unwrap();
        let text = code.trim();

        if let Some((header, tail)) = text.split_once('{')
            && header.trim() == "output"
            && matches!(tail.trim(), "" | "}")
        {
            if found {
                return Err("duplicate output block".into());
            }

            found = true;
            inside = tail.trim().is_empty();

            if !inside {
                let close = code.rfind('}').unwrap();
                out.push_str(&line[..close]);
                out.push_str(nl);
                missing(&mut out, seen);
                out.push_str(&line[close..]);
                continue;
            }
        } else if inside && text == "}" {
            missing(&mut out, seen);
            inside = false;
        } else if inside
            && let Some((key, value)) = code.split_once('=')
            && let Some(i) = fields.iter().position(|(name, _)| *name == key.trim())
        {
            let start = key.len() + 1 + (value.len() - value.trim_start().len());
            let end = start + value.trim().len();
            out.push_str(&line[..start]);
            out.push_str(&fields[i].1);
            out.push_str(&line[end..]);
            seen[i] = true;
            continue;
        }

        out.push_str(line);
    }

    if inside {
        return Err("unclosed output block".into());
    }

    if !found {
        if !src.is_empty() && !src.ends_with('\n') {
            out.push_str(nl);
        }

        out.push_str("output {");
        out.push_str(nl);
        missing(&mut out, seen);
        out.push('}');
        out.push_str(nl);
    }

    Ok(out)
}
