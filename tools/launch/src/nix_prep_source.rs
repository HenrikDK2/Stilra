//! Archive-source discovery in a derivation graph for cloud Nix preparation.

use crate::common::Result;
use crate::common::json::Json;
use crate::nix_prep_state::required_store_path;

const STORE_PREFIX: &str = "/nix/store/";

fn truthy(value: &Json) -> bool {
    match value {
        Json::Null => false,
        Json::Bool(flag) => *flag,
        Json::Num(number) => *number != 0.0,
        Json::Str(text) => !text.is_empty(),
        Json::Arr(items) => !items.is_empty(),
        Json::Obj(fields) => !fields.is_empty(),
    }
}

pub struct Source {
    pub owner: String,
    pub repo: String,
    pub rev: String,
    pub name: String,
    pub expected: String,
}

/// The archive source a derivation fetches, or `None` for anything else.
pub fn archive_source(info: &Json) -> Result<Option<Source>> {
    let structured = info.get("structuredAttrs");
    let attrs = if truthy(structured) {
        structured
    } else {
        info.get("env")
    };

    if attrs.get("githubBase").as_str() != Some("github.com") || !truthy(attrs.get("rev")) {
        return Ok(None);
    }

    let strip_root = attrs.get("stripRoot");
    let default_strip = matches!(strip_root, Json::Null);

    if truthy(attrs.get("fetchSubmodules"))
        || truthy(attrs.get("forceFetchGit"))
        || !(default_strip || truthy(strip_root))
    {
        return Ok(None); // fetchgit-based variants already use git.
    }

    let name = text(info.get("name"), "derivation name")?;
    let out = info.get("outputs").get("out");

    if !matches!(out, Json::Obj(_)) {
        return Err(format!("unresolved output path for {name}"));
    }

    // Newer Nix omits the path of fixed-output outputs; env.out has it.
    let path = out.get("path").as_str().filter(|path| !path.is_empty());
    let env_out = info.get("env").get("out").as_str();
    let Some(expected) = path.or(env_out).filter(|path| !path.is_empty()) else {
        return Err(format!("unresolved output path for {name}"));
    };
    let expected = if expected.starts_with(STORE_PREFIX) {
        expected.to_string()
    } else {
        format!("{STORE_PREFIX}{expected}")
    };

    Ok(Some(Source {
        owner: text(attrs.get("owner"), "owner")?,
        repo: text(attrs.get("repo"), "repo")?,
        rev: text(attrs.get("rev"), "rev")?,
        name,
        expected: required_store_path(&expected)?,
    }))
}

pub fn text(value: &Json, what: &str) -> Result<String> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("missing {what}"))
}
