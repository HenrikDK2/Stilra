//! Host-tool launcher: validate the bounded Cargo input fingerprint, then exec the cached tool
//! binary or build it. Std only, so `tools/scripts/dev/lib/launcher` compiles it with `rustc`.

mod artifacts;
mod cache;
mod cargo;
mod eligible;
mod graph;
mod gzip;
mod hash;
#[path = "../../common/src/inflate.rs"]
mod inflate;
mod inputs;
mod invalidate;
mod inventory;
mod inventory_scan;
mod json;
mod json_parse;
mod py;
mod realpath;
mod registry;
mod routes;
#[path = "../../common/src/sha256.rs"]
mod sha256;
mod sys;
mod tar;
mod toml;
mod toml_lex;

use std::io;

/// How validation stops short of a binary to execute.
#[derive(Debug)]
pub enum Error {
    /// Report `launcher: message` and exit 1.
    Fail(String),
    /// A Cargo or compiler query failed; exit with its status, it already reported.
    Exit(i32),
    /// Selected paths moved during validation: restart it.
    Changed,
    /// Exact in-place invalidation is not provable; let Cargo clean the crate instead.
    Unsafe,
}

pub const UNSAFE: &str = "cannot safely invalidate reused regex-lite development artifacts; \
    clean their outputs with cargo clean --profile stilra-host -p regex-lite@0.1.9, then rerun the launcher";

/// An `OSError` for `path`, worded like Python's.
pub fn os_error(error: &io::Error, path: &[u8]) -> Error {
    Error::Fail(py::os_error(error, path))
}

/// `value[key]`, failing like a Python `KeyError`.
pub fn field<'a>(value: &'a json::Json, key: &str) -> Result<&'a json::Json, Error> {
    value
        .get(key)
        .ok_or_else(|| Error::Fail(format!("'{key}'")))
}

fn main() {
    let code = match cache::main(
        std::env::args_os()
            .skip(1)
            .map(|arg| arg.into_encoded_bytes())
            .collect(),
    ) {
        Ok(never) => match never {},
        Err(Error::Fail(message)) => {
            eprintln!("launcher: {message}");
            1
        }
        Err(Error::Exit(code)) => code,
        Err(Error::Changed) => {
            eprintln!("launcher: launcher inputs changed during validation; try again");
            1
        }
        Err(Error::Unsafe) => {
            eprintln!("launcher: {UNSAFE}");
            1
        }
    };
    std::process::exit(code);
}
