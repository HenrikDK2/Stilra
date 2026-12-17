//! Distribution files: `pNN MS` percentile lines, or one bare `MS` per frame (a trace).
//! `#` starts a comment; the two forms do not mix.

use super::Kind;
use std::{fs, io, path::Path};

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub(super) fn number(text: &str) -> io::Result<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or_else(|| invalid(format!("expected a non-negative number, got {text:?}")))
}

pub(super) fn millis(text: &str) -> io::Result<u64> {
    Ok((number(text)? * 1e6) as u64)
}

pub(super) fn file(path: &Path) -> io::Result<Kind> {
    let text = fs::read_to_string(path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "GPU model {}: {error}; expected {}",
                path.display(),
                super::NAMES
            ),
        )
    })?;
    text_kind(&text).map_err(|error| invalid(format!("{}: {error}", path.display())))
}

pub(super) fn text_kind(text: &str) -> io::Result<Kind> {
    let mut points = Vec::new();
    let mut trace = Vec::new();

    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }

        match line.split_once(char::is_whitespace) {
            Some((name, value)) => {
                let percent = name
                    .strip_prefix('p')
                    .map(number)
                    .transpose()?
                    .filter(|p| *p <= 100.0)
                    .ok_or_else(|| invalid(format!("expected pNN, got {name:?}")))?;
                points.push((percent / 100.0, millis(value)?));
            }
            None => trace.push(millis(line)?),
        }
    }

    match (points.is_empty(), trace.is_empty()) {
        (false, true) => {
            points.sort_by(|a, b| a.0.total_cmp(&b.0));
            Ok(Kind::Percentiles(points))
        }
        (true, false) => Ok(Kind::Trace(trace)),
        (true, true) => Err(invalid("no samples".into())),
        (false, false) => Err(invalid("mixes percentile and trace lines".into())),
    }
}
