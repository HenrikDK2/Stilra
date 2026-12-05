//! Rewrites the `dock` line of the config file so pinning an app survives restarts.

use std::{fs, io, path::Path};
use stilra_config::{block_header, uncomment};

/// Sets `dock = ids` in the `panel` block of the config file at `path`, creating the
/// block or the file when missing. Other lines stay as they are.
pub fn set_dock(path: &Path, ids: &[String]) -> io::Result<()> {
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };

    let edited = with_dock(&source, ids);
    let temporary = path.with_extension("tmp");

    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }

    fs::write(&temporary, edited)?;

    fs::rename(&temporary, path)
}

/// `source` with its panel block's `dock` line set to `ids`.
fn with_dock(source: &str, ids: &[String]) -> String {
    let line = format!("    dock = {}", ids.join(" "));
    let line = line.trim_end().to_string();
    let mut output: Vec<String> = Vec::new();
    let mut in_panel = false;
    let mut depth = 0;
    let mut written = false;

    for text in source.lines() {
        let code = uncomment(text);
        let code = code.trim();
        let header = block_header(code);

        if let Some(name) = header
            && depth == 0
        {
            in_panel = name.trim() == "panel";
        }

        if header.is_some() && !code.ends_with('}') {
            depth += 1;
        } else if code == "}" {
            depth -= 1;

            if depth == 0 && in_panel && !written {
                output.push(line.clone());
                written = true;
            }
        }

        let is_dock = in_panel
            && depth == 1
            && header.is_none()
            && code
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == "dock");

        if is_dock {
            if !written {
                output.push(line.clone());
                written = true;
            }

            continue;
        }

        output.push(text.to_string());
    }

    if !written {
        output.push("panel {".to_string());
        output.push(line);
        output.push("}".to_string());
    }

    let mut edited = output.join("\n");
    edited.push('\n');

    edited
}
