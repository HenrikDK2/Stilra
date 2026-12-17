//! `stilra-zerotier-import FORMATS IMPORTS DESTINATION`: publish allowlisted fields from
//! administrator-supplied offline ZeroTier member directories.
//!
//! FORMATS is a JSON object mapping lowercase 16-digit network IDs to export formats
//! (`central`, `legacy`, `controller`, `manual`). Each `IMPORTS/<id>.json` becomes
//! `DESTINATION/<id>.json`; a missing or rejected export withdraws the published file.

mod directory;
mod export;
mod json;
mod parse;
mod scalar;
mod text;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_rules;

use json::Json;
use std::path::Path;
use std::process::ExitCode;

const REJECTED: &str = "Invalid or unreadable ZeroTier export. Check format, size and network ID.";

/// Networks in file order; a repeated ID keeps its first position and its last format.
fn networks(formats: &Path) -> Result<Vec<(String, Json)>, String> {
    let bytes =
        std::fs::read(formats).map_err(|error| format!("{}: {error}", formats.display()))?;
    let Json::Obj(fields) = Json::parse(&bytes)? else {
        return Err("formats file must be a JSON object".into());
    };
    let mut unique: Vec<(String, Json)> = Vec::new();

    for (network, provider) in fields {
        match unique.iter_mut().find(|(name, _)| *name == network) {
            Some(existing) => existing.1 = provider,
            None => unique.push((network, provider)),
        }
    }

    Ok(unique)
}

fn run(arguments: &[String]) -> Result<bool, String> {
    let [formats, imports, destination] = arguments else {
        return Err("usage: stilra-zerotier-import FORMATS IMPORTS DESTINATION".into());
    };

    export::refresh(
        &networks(Path::new(formats))?,
        Path::new(imports),
        Path::new(destination),
    )
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    match run(&arguments) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("{REJECTED}");
            ExitCode::FAILURE
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
