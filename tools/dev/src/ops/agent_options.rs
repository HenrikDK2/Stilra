//! Parse task selectors and explicit same-session context-delivery options.

use super::agent_documents::{COMMON, append, role_path};
use super::agent_routes;
use crate::common::Result;
use std::path::{Component, Path};
use std::slice::Iter;

const USAGE: &str = "usage: agent-context lead|worker [--list | --explain] [--area NAME ...] [--session ID] [--manifest OUT] [--since IN] [--max-bytes N] [PATH ...]; supply an area or path";

pub(super) struct Selection<'a> {
    pub role: &'a str,
    pub list: bool,
    pub explain: bool,
    pub session: Option<&'a str>,
    pub manifest: Option<&'a str>,
    pub since: Option<&'a str>,
    pub max_bytes: Option<usize>,
    pub scopes: Vec<(String, Vec<&'static str>)>,
    pub documents: Vec<&'static str>,
}

fn selector_path(value: &str) -> Result<String> {
    let path = Path::new(value);
    let unsafe_part = path.components().any(|part| {
        matches!(
            part,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    });

    if value.contains(['\\', ':']) || value.chars().any(char::is_control) || unsafe_part {
        return Err(format!(
            "unsafe task path {value:?}: use a repository-relative path"
        ));
    }

    let parts: Vec<&str> = value
        .split('/')
        .filter(|part| !matches!(*part, "" | "."))
        .collect();

    if parts.is_empty() {
        return Err("empty task path: use --area general for repository-wide work".into());
    }

    Ok(parts.join("/"))
}

fn next_value<'a>(arguments: &mut Iter<'a, String>, flag: &str) -> Result<&'a str> {
    arguments
        .next()
        .map(String::as_str)
        .ok_or_else(|| format!("{flag} requires a value"))
}

fn set_once<'a>(slot: &mut Option<&'a str>, flag: &str, value: &'a str) -> Result<()> {
    if slot.replace(value).is_some() {
        return Err(format!("{flag} may only be supplied once"));
    }

    Ok(())
}

fn add_area(selected: &mut Selection<'_>, area: &str) -> Result<()> {
    let documents = agent_routes::area(area).ok_or_else(|| {
        format!(
            "unknown agent area {area:?}; choose {}",
            agent_routes::names()
        )
    })?;
    append(&mut selected.documents, documents);
    selected
        .scopes
        .push((format!("area {area}"), documents.to_vec()));
    Ok(())
}

fn byte_limit(value: &str) -> Result<usize> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("--max-bytes requires a nonnegative integer".into());
    }

    value
        .parse()
        .map_err(|_| "--max-bytes is outside the supported byte range".into())
}

fn argument<'a>(
    selected: &mut Selection<'a>,
    value: &'a str,
    arguments: &mut Iter<'a, String>,
) -> Result<()> {
    match value {
        "--list" => selected.list = true,
        "--explain" => selected.explain = true,
        "--area" => add_area(selected, next_value(arguments, value)?)?,
        "--session" => set_once(&mut selected.session, value, next_value(arguments, value)?)?,
        "--manifest" => set_once(&mut selected.manifest, value, next_value(arguments, value)?)?,
        "--since" => set_once(&mut selected.since, value, next_value(arguments, value)?)?,
        "--max-bytes" => {
            if selected.max_bytes.is_some() {
                return Err("--max-bytes may only be supplied once".into());
            }

            selected.max_bytes = Some(byte_limit(next_value(arguments, value)?)?);
        }
        option if option.starts_with('-') => {
            return Err(format!("unknown agent-context option {option:?}; {USAGE}"));
        }
        value => {
            let path = selector_path(value)?;
            let documents = agent_routes::for_path(&path);
            append(&mut selected.documents, &documents);
            selected.scopes.push((format!("path {path}"), documents));
        }
    }

    Ok(())
}

fn validate_options(selected: &Selection<'_>) -> Result<()> {
    if selected.scopes.is_empty() || (selected.list && selected.explain) {
        return Err(USAGE.into());
    }

    if (selected.list || selected.explain)
        && (selected.manifest.is_some() || selected.max_bytes.is_some())
    {
        return Err("metadata modes cannot use --manifest or --max-bytes".into());
    }

    if selected.session.is_none() && (selected.manifest.is_some() || selected.since.is_some()) {
        return Err("--manifest and --since require --session ID".into());
    }

    if let Some(session) = selected.session
        && (session.is_empty()
            || !session
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte)))
    {
        return Err(
            "--session requires a nonempty identifier using letters, digits, ., _ or -".into(),
        );
    }

    Ok(())
}

pub(super) fn selection(args: &[String]) -> Result<Selection<'_>> {
    let Some((role, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let role_doc =
        role_path(role).ok_or_else(|| format!("unknown agent role {role:?}; {USAGE}"))?;
    let mut selected = Selection {
        role,
        list: false,
        explain: false,
        session: None,
        manifest: None,
        since: None,
        max_bytes: None,
        scopes: Vec::new(),
        documents: vec![COMMON[0], COMMON[1], role_doc],
    };
    append(&mut selected.documents, &COMMON[2..]);
    append(&mut selected.documents, agent_routes::GENERAL);
    let mut arguments = rest.iter();

    while let Some(value) = arguments.next() {
        argument(&mut selected, value, &mut arguments)?;
    }

    validate_options(&selected)?;
    Ok(selected)
}
