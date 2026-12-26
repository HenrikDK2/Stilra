//! The supported Cargo graph: tool components, compiler selection and dependency records.

use crate::json::Json;
use crate::{Error, os_error, py};

pub const PIN: &str = "1.102.0-nightly";
/// Explicit members below the workspace globs. Track their manifests even when a tool
/// does not link them, since Cargo unifies features across the workspace.
pub const NESTED_MEMBERS: [&str; 39] = [
    "libs/facade/app/artwork",
    "libs/facade/app/runtime",
    "libs/facade/app/surfaces",
    "libs/platform/os/api",
    "libs/platform/os/files",
    "libs/platform/sys-vulkan/api",
    "libs/platform/sys/mapping",
    "libs/platform/sys/runtime",
    "libs/protocol/dbus/wire",
    "libs/protocol/pipewire/codec",
    "libs/protocol/wlclient/transport",
    "libs/services/desktop/api",
    "libs/services/desktop/entries",
    "libs/services/desktop/launch",
    "libs/services/desktop/picker",
    "libs/services/desktop/search",
    "libs/services/network/api",
    "libs/services/network/client",
    "libs/support/trace/resources",
    "libs/toolkit/icons/api",
    "libs/toolkit/icons/pixels",
    "libs/toolkit/icons/themes",
    "libs/toolkit/image/api",
    "libs/toolkit/image/decode",
    "libs/toolkit/image/encode",
    "libs/toolkit/image/render",
    "libs/toolkit/image/thumbnail",
    "libs/toolkit/image/wallpaper",
    "libs/toolkit/ui-core/paint",
    "libs/toolkit/ui/controls",
    "libs/toolkit/ui/dialogs",
    "libs/toolkit/ui/lists",
    "libs/toolkit/ui/previews",
    "packages/stilra-files/samba-admin/api",
    "packages/stilra-files/samba-admin/client",
    "packages/stilra-wm/core/api",
    "packages/stilra-wm/kms/api",
    "packages/stilra-wm/profile-report/api",
    "packages/stilra-wm/session/api",
];

/// Reviewed workspace libraries a tool may link, keyed by tool: name -> directory.
pub const LIBRARIES: [(&str, &[(&str, &str)]); 2] = [
    (
        "bench",
        &[
            ("score", "libs/support/score"),
            ("fixtures", "libs/support/fixtures"),
        ],
    ),
    ("dev", &[("file-uri", "libs/platform/file-uri")]),
];

/// Local packages whose sources build the tool, as (name, repository-relative directory).
pub fn components(tool: &str) -> Vec<(String, String)> {
    let mut parts = vec![
        (tool.to_owned(), format!("tools/{tool}")),
        ("common".into(), "tools/common".into()),
    ];
    for (owner, libraries) in LIBRARIES {
        if owner == tool {
            parts.extend(
                libraries
                    .iter()
                    .map(|(name, path)| ((*name).to_owned(), (*path).to_owned())),
            );
        }
    }
    parts
}

pub fn is_config(path: &[u8]) -> bool {
    path.ends_with(b"/config") || path.ends_with(b"/config.toml")
}

/// A selector config as TOML; `None` when the strict parser cannot vouch for its meaning.
pub fn config(path: &[u8]) -> Result<Option<Json>, Error> {
    let text = std::fs::read(py::path(path)).map_err(|error| os_error(&error, path))?;
    Ok(crate::toml::parse(&text).ok())
}

/// No variable or Cargo config redirects the compiler away from the toolchain on PATH.
pub fn default_compiler(
    environment: &crate::inputs::Env,
    selectors: &[Vec<u8>],
) -> Result<bool, Error> {
    const KEYS: [&str; 3] = ["RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"];
    let mut redirected: Vec<String> = KEYS.iter().map(|name| (*name).to_owned()).collect();
    redirected.extend(KEYS.iter().map(|name| format!("CARGO_BUILD_{name}")));
    if redirected
        .iter()
        .any(|name| environment.get(name).is_some_and(|value| !value.is_empty()))
    {
        return Ok(false);
    }
    let mut configured = redirected;
    configured.extend(
        [
            "PATH",
            "HOME",
            "CARGO_HOME",
            "RUSTUP_HOME",
            "RUSTUP_TOOLCHAIN",
        ]
        .map(str::to_owned),
    );
    for path in selectors {
        if !is_config(path) || !py::isfile(path) {
            continue;
        }
        let Some(config) = config(path)? else {
            return Ok(false);
        };
        let build = config.get("build").cloned().unwrap_or_else(Json::obj);
        let env = config.get("env").cloned().unwrap_or_else(Json::obj);
        let (Some(_), Some(env)) = (build.as_obj(), env.as_obj()) else {
            return Ok(false);
        };
        if config.get("include").is_some_and(Json::truthy)
            || KEYS.iter().any(|name| {
                build
                    .get(&name.to_lowercase().replace('_', "-"))
                    .is_some_and(Json::truthy)
            })
            || env
                .iter()
                .any(|(name, _)| configured.iter().any(|known| known.as_bytes() == name))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `str.isspace` for one character.
fn space(value: char) -> bool {
    value.is_whitespace() || ('\x1c'..='\x1f').contains(&value)
}

/// Inputs Cargo recorded for `binary` in its `.d` file, normalized like `os.path.normpath`.
pub fn dependencies(binary: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut record = binary.to_vec();
    record.extend_from_slice(b".d");
    let bytes = std::fs::read(py::path(&record)).ok()?;
    let text = String::from_utf8(bytes)
        .ok()?
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let line = text.replace("\\\n", "");
    let (_, body) = line.split_once(": ")?;
    let mut words = Vec::new();
    let mut word = String::new();
    let mut escaped = false;
    let finish = |word: &mut String, words: &mut Vec<Vec<u8>>| {
        if !word.is_empty() {
            words.push(py::normpath(word.replace("$$", "$").as_bytes()));
            word.clear();
        }
    };
    for value in body.split('\n').next().unwrap_or_default().chars() {
        if escaped {
            word.push(value);
            escaped = false;
        } else if value == '\\' {
            escaped = true;
        } else if space(value) {
            finish(&mut word, &mut words);
        } else {
            word.push(value);
        }
    }
    if escaped {
        return None;
    }
    finish(&mut word, &mut words);
    Some(words)
}

#[cfg(test)]
mod tests;
