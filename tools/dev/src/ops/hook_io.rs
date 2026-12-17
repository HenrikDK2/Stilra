//! Plumbing shared by the Claude Code hook commands: stdin text in, exit code and output out.
//! Any failure to parse or compute allows the call (fail open); only exit 2 blocks.

use crate::common::json::Json;
use std::io::Read;
use std::process::ExitCode;

/// What a hook prints and how it exits.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub code: u8,
    pub out: String,
    pub err: String,
}

impl Outcome {
    pub fn allow() -> Self {
        Self::default()
    }

    /// Exit 2 with the reason on stderr: the harness blocks the call.
    pub fn block(reason: &str) -> Self {
        Self {
            code: 2,
            err: reason.to_string(),
            ..Self::default()
        }
    }

    /// Exit 0 with one JSON document on stdout.
    pub fn json(value: &Json) -> Self {
        Self {
            out: value.write(),
            ..Self::default()
        }
    }
}

/// `{"hookSpecificOutput": {"hookEventName": event, ...fields}}`.
pub fn specific(event: &str, fields: Vec<(&str, Json)>) -> Json {
    let mut body = vec![("hookEventName".to_string(), Json::Str(event.to_string()))];
    body.extend(fields.into_iter().map(|(k, v)| (k.to_string(), v)));

    Json::Obj(vec![("hookSpecificOutput".to_string(), Json::Obj(body))])
}

/// Python truthiness of a JSON value.
pub fn truthy(value: &Json) -> bool {
    match value {
        Json::Null => false,
        Json::Bool(flag) => *flag,
        Json::Num(number) => *number != 0.0,
        Json::Str(text) => !text.is_empty(),
        Json::Arr(items) => !items.is_empty(),
        Json::Obj(fields) => !fields.is_empty(),
    }
}

/// Member of an object only when the key is present (`Json::get` also maps absent to `Null`).
pub fn field<'a>(node: &'a Json, key: &str) -> Option<&'a Json> {
    node.fields().iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// The working directory the harness reports, else the process's own.
pub fn cwd_of(data: &Json) -> std::path::PathBuf {
    data.get("cwd")
        .as_str()
        .filter(|cwd| !cwd.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default()
}

/// Run `handler` on the hook's stdin; unreadable input allows.
pub fn serve(handler: impl Fn(&str) -> Outcome) -> ExitCode {
    let mut input = String::new();

    if std::io::stdin().read_to_string(&mut input).is_err() {
        return ExitCode::SUCCESS;
    }

    let outcome = handler(&input);

    if !outcome.out.is_empty() {
        println!("{}", outcome.out);
    }

    if !outcome.err.is_empty() {
        eprintln!("{}", outcome.err);
    }

    ExitCode::from(outcome.code)
}
