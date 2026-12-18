//! Hand-written upstream ABIs (`nix/upstream-pins.toml`) still match the releases in flake.lock's
//! nixpkgs, so a `nix flake update` that moves one fails here before any build. Procedure:
//! docs/development/upstream-pins.md.

use crate::common::{Result, finish, process, repo, toml};
use std::path::Path;
use std::process::ExitCode;

pub const MANIFEST: &str = "nix/upstream-pins.toml";
const PROCEDURE: &str = "docs/development/upstream-pins.md";

/// One `[[pin]]` entry.
#[derive(Debug)]
pub struct Pin {
    pub name: String,
    pub nixpkgs: String,
    pub pinned: String,
    pub min: Option<String>,
    pub verified: Option<String>,
    /// Version components compared with the locked release: 3 (`patch`) or 2 (`minor`).
    pub precision: usize,
    pub files: Vec<String>,
    pub text: Vec<String>,
}

pub fn parse(manifest: &str) -> Result<Vec<Pin>> {
    let root = toml::parse(manifest)?;
    let strings = |entry: &toml::Value, key: &str| -> Vec<String> {
        entry
            .list(key)
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    };
    let mut pins = Vec::new();

    for entry in root.list("pin") {
        let field = |key: &str| {
            entry
                .str_of(key)
                .map(str::to_owned)
                .ok_or_else(|| format!("{MANIFEST}: a [[pin]] lacks `{key}`"))
        };
        let precision = match entry.str_of("match").unwrap_or("patch") {
            "patch" => 3,
            "minor" => 2,
            other => return Err(format!("{MANIFEST}: match `{other}` is not patch or minor")),
        };

        pins.push(Pin {
            name: field("name")?,
            nixpkgs: field("nixpkgs")?,
            pinned: field("pinned")?,
            min: entry.str_of("min").map(str::to_owned),
            verified: entry.str_of("verified").map(str::to_owned),
            precision,
            files: strings(entry, "files"),
            text: strings(entry, "text"),
        });
    }

    if pins.is_empty() {
        return Err(format!("{MANIFEST}: no [[pin]] entries"));
    }

    Ok(pins)
}

/// Leading numeric components (`1.6.12-rc1` gives 1, 6, 12).
fn components(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map_while(|part| {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .collect()
}

/// One line per problem; `locked` answers the release of a nixpkgs attribute.
pub fn problems(
    root: &Path,
    pins: &[Pin],
    mut locked: impl FnMut(&str) -> Result<String>,
) -> Vec<String> {
    let mut found = Vec::new();

    for pin in pins {
        let name = &pin.name;
        let order = [
            pin.min.as_deref(),
            Some(&pin.pinned),
            pin.verified.as_deref(),
        ];
        let order: Vec<_> = order.into_iter().flatten().map(components).collect();

        if order.windows(2).any(|pair| pair[0] > pair[1]) {
            found.push(format!(
                "{name}: {MANIFEST} needs min <= pinned <= verified, got {:?} <= {} <= {:?}.",
                pin.min, pin.pinned, pin.verified
            ));
        }

        for file in &pin.files {
            let Ok(source) = std::fs::read_to_string(root.join(file)) else {
                found.push(format!(
                    "{name}: {file} is missing; fix `files` in {MANIFEST}."
                ));
                continue;
            };

            for template in &pin.text {
                let want = template
                    .replace("{pinned}", &pin.pinned)
                    .replace("{min}", pin.min.as_deref().unwrap_or(""));

                if !source.contains(&want) {
                    found.push(format!(
                        "{name}: {file} lacks `{want}`; the code and {MANIFEST} disagree. \
                         Update both together ({PROCEDURE})."
                    ));
                }
            }
        }

        match locked(&pin.nixpkgs) {
            Ok(release) => {
                let precision = pin.precision;
                let short = |v: &str| {
                    components(v)
                        .into_iter()
                        .take(precision)
                        .collect::<Vec<_>>()
                };

                if short(&release) != short(&pin.pinned) {
                    found.push(format!(
                        "{name}: flake.lock's nixpkgs has {} {release}, but Stilra's hand-written \
                         code is pinned to {}. Re-verify it against {release} and update the pin \
                         ({PROCEDURE}), or keep the previous nixpkgs.",
                        pin.nixpkgs, pin.pinned
                    ));
                }
            }
            Err(error) => found.push(format!("{name}: cannot read the locked release: {error}")),
        }
    }

    found
}

/// The release of `attribute` in the nixpkgs that flake.lock pins.
fn locked_release(attribute: &str) -> Result<String> {
    let installable = format!("nixpkgs#{attribute}.version");
    let args = [
        "eval",
        "--raw",
        "--no-write-lock-file",
        "--inputs-from",
        ".",
    ];
    let mut args = args.to_vec();
    args.push(&installable);
    let output = process::stdout("nix", &args)?;

    Ok(String::from_utf8_lossy(&output).trim().to_owned())
}

pub fn run(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        return finish(Err("usage: check-pins".into()));
    }

    let root = repo::root();
    let pins = std::fs::read_to_string(root.join(MANIFEST))
        .map_err(|error| format!("{MANIFEST}: {error}"))
        .and_then(|text| parse(&text));

    match pins.map(|pins| problems(root, &pins, locked_release)) {
        Ok(found) if found.is_empty() => ExitCode::SUCCESS,
        Ok(found) => {
            println!("{}", found.join("\n"));
            ExitCode::FAILURE
        }
        Err(message) => finish(Err(message)),
    }
}

#[cfg(test)]
mod tests;
