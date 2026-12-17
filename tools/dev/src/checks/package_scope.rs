//! Explain component inputs and compare Nix selection with locked Cargo metadata.

use super::package_source::PACKAGES;
use crate::common::json::Json;
use crate::common::{Result, finish};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const EXPRESSION: &str = "
  packages:
    let components = builtins.filter (name: packages.${name} ? sourceScope)
      (builtins.attrNames packages);
    in builtins.listToAttrs (map (name: {
      inherit name; value = packages.${name}.sourceScope;
    }) components)
";

fn scopes() -> Result<Json> {
    let output = Command::new("nix")
        .args([
            "eval",
            "--no-write-lock-file",
            "--json",
            ".#packages.x86_64-linux",
            "--apply",
        ])
        .arg(EXPRESSION)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("nix: {e}"))?;

    if !output.status.success() {
        return Err(format!("nix eval failed ({})", output.status));
    }

    Json::parse(&String::from_utf8_lossy(&output.stdout))
}

fn strings(json: &Json) -> Vec<&str> {
    json.items().iter().filter_map(Json::as_str).collect()
}

/// Cargo manifest directories a component needs: its crates and their normal/build path closure.
fn closure(
    scope: &Json,
    members: &[(PathBuf, &Json)],
    crates: &[(&str, PathBuf)],
) -> Result<BTreeSet<PathBuf>> {
    let mut pending = Vec::new();

    for name in strings(scope.get("crates")) {
        // perf-ok: one scan per component crate over about a hundred workspace crates
        let found = crates.iter().find(|(crate_name, _)| *crate_name == name);
        pending.push(
            found
                .ok_or_else(|| format!("unknown crate {name}"))?
                .1
                .clone(),
        );
    }

    let mut required = BTreeSet::new();

    while let Some(member) = pending.pop() {
        if !required.insert(member.clone()) {
            continue;
        }

        // perf-ok: one scan per required member over about a hundred workspace crates
        let package = members.iter().find(|(dir, _)| *dir == member);
        let (_, package) =
            package.ok_or_else(|| format!("not a Cargo member: {}", member.display()))?;

        for dep in package.get("dependencies").items() {
            let build_or_normal =
                matches!(dep.get("kind"), Json::Null) || dep.get("kind").as_str() == Some("build");

            if let Some(path) = dep.get("path").as_str().filter(|_| build_or_normal) {
                pending.push(PathBuf::from(path));
            }
        }
    }

    Ok(required)
}

/// Nix can also include resource owners outside Cargo's dependency graph.
/// Report lines are pushed to `lines` as they are found, so a later failure keeps them.
fn check(selection: &Json, metadata: &Json, lines: &mut Vec<String>) -> Result<()> {
    let names: BTreeSet<&str> = selection
        .fields()
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    let expected: BTreeSet<&str> = PACKAGES.iter().copied().collect();

    if names != expected {
        let diff: Vec<&str> = names.symmetric_difference(&expected).copied().collect();
        return Err(format!("component inventory changed: {diff:?}"));
    }

    let root = Path::new(metadata.get("workspace_root").as_str().unwrap_or(""));
    let packages = metadata.get("packages").items();
    let manifest_dir = |p: &Json| {
        PathBuf::from(p.get("manifest_path").as_str().unwrap_or(""))
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    };
    let members: Vec<(PathBuf, &Json)> = packages.iter().map(|p| (manifest_dir(p), p)).collect();
    let crates: Vec<(&str, PathBuf)> = packages
        .iter()
        .map(|p| (p.get("name").as_str().unwrap_or(""), manifest_dir(p)))
        .collect();

    for (name, scope) in selection.fields() {
        if scope.get("filtered").as_bool() != Some(true) {
            let fallback = strings(scope.get("fallback"));

            if fallback.is_empty() {
                return Err(format!("{name}: unexplained full source"));
            }

            lines.push(format!("{name}: full source ({})", fallback.join(", ")));
            continue;
        }

        let required = closure(scope, &members, &crates)?;
        let selected: BTreeSet<&str> = strings(scope.get("selected")).into_iter().collect();
        let missing: Vec<String> = required
            .iter()
            .map(|path| {
                path.strip_prefix(root)
                    .unwrap_or(path)
                    .display()
                    .to_string()
            })
            .filter(|path| !selected.contains(path.as_str()))
            .collect();

        if !missing.is_empty() {
            return Err(format!("{name}: missing Cargo members: {missing:?}"));
        }

        lines.push(format!("{name}: covers {} Cargo members", required.len()));
    }

    Ok(())
}

/// `json.dumps(value, indent=2)`.
fn pretty(json: &Json, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth + 1);
    let end = "  ".repeat(depth);

    match json {
        Json::Arr(items) if !items.is_empty() => {
            out.push_str("[\n");

            for (index, item) in items.iter().enumerate() {
                out.push_str(&pad);
                pretty(item, depth + 1, out);
                out.push_str(if index + 1 < items.len() { ",\n" } else { "\n" });
            }

            out.push_str(&end);
            out.push(']');
        }
        Json::Obj(fields) if !fields.is_empty() => {
            out.push_str("{\n");

            for (index, (key, value)) in fields.iter().enumerate() {
                out.push_str(&pad);
                out.push_str(&Json::Str(key.clone()).write());
                out.push_str(": ");
                pretty(value, depth + 1, out);
                out.push_str(if index + 1 < fields.len() {
                    ",\n"
                } else {
                    "\n"
                });
            }

            out.push_str(&end);
            out.push('}');
        }
        other => out.push_str(&other.write()),
    }
}

fn explain(args: &[String]) -> Result<()> {
    let component = match args {
        [] => None,
        [name] if PACKAGES.contains(&name.as_str()) => Some(name),
        _ => return Err(format!("usage: package-scope [{}]", PACKAGES.join("|"))),
    };
    let selection = scopes()?;

    if let Some(name) = component {
        let mut text = String::new();
        pretty(selection.get(name), 0, &mut text);
        println!("{text}");

        return Ok(());
    }

    let metadata = {
        let flags = [
            "metadata",
            "--locked",
            "--offline",
            "--format-version",
            "1",
            "--no-deps",
        ];
        let bytes = crate::common::process::stdout("cargo", &flags)?;
        Json::parse(&String::from_utf8_lossy(&bytes))?
    };
    let mut lines = Vec::new();
    let result = check(&selection, &metadata, &mut lines);

    for line in lines {
        println!("{line}");
    }

    result
}

pub fn run(args: &[String]) -> ExitCode {
    finish(explain(args))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        metadata: Json,
        scopes: Vec<(String, Json)>,
    }

    fn member(name: &str, deps: &[(&str, Option<&str>)]) -> Json {
        let dep = |(path, kind): &(&str, Option<&str>)| {
            Json::Obj(vec![
                ("path".into(), Json::Str(format!("/repo/{path}"))),
                (
                    "kind".into(),
                    kind.map_or(Json::Null, |k| Json::Str(k.into())),
                ),
            ])
        };

        Json::Obj(vec![
            ("name".into(), Json::Str(name.into())),
            (
                "manifest_path".into(),
                Json::Str(format!("/repo/{name}/Cargo.toml")),
            ),
            (
                "dependencies".into(),
                Json::Arr(deps.iter().map(dep).collect()),
            ),
        ])
    }

    fn list(items: &[&str]) -> Json {
        Json::Arr(items.iter().map(|s| Json::Str((*s).into())).collect())
    }

    fn filtered(selected: &[&str]) -> Json {
        Json::Obj(vec![
            ("crates".into(), list(&["app"])),
            ("filtered".into(), Json::Bool(true)),
            ("selected".into(), list(selected)),
        ])
    }

    fn fixture() -> Fixture {
        let packages = vec![
            member("app", &[("service", None), ("test", Some("dev"))]),
            member("service", &[("builder", Some("build"))]),
            member("builder", &[]),
            member("test", &[]),
        ];
        let metadata = Json::Obj(vec![
            ("workspace_root".into(), Json::Str("/repo".into())),
            ("packages".into(), Json::Arr(packages)),
        ]);
        let all = ["app", "service", "builder", "resource-owner"];

        Fixture {
            metadata,
            scopes: PACKAGES
                .iter()
                .map(|n| ((*n).to_string(), filtered(&all)))
                .collect(),
        }
    }

    fn run_check(case: &Fixture) -> Result<()> {
        check(
            &Json::Obj(case.scopes.clone()),
            &case.metadata,
            &mut Vec::new(),
        )
    }

    fn scope_mut<'a>(case: &'a mut Fixture, name: &str) -> &'a mut Json {
        &mut case.scopes.iter_mut().find(|(n, _)| n == name).unwrap().1
    }

    #[test]
    fn build_dependency_is_required_even_when_tree_targets_match() {
        let mut f = fixture();
        run_check(&f).unwrap();
        *scope_mut(&mut f, "files") = filtered(&["app", "service", "resource-owner"]);

        let error = run_check(&f).unwrap_err();

        assert!(error.starts_with("files: missing Cargo members"), "{error}");
        assert!(error.contains("builder"), "{error}");
    }

    #[test]
    fn full_source_requires_an_explanation() {
        let mut f = fixture();
        let full = |fallback: &[&str]| {
            Json::Obj(vec![
                ("filtered".into(), Json::Bool(false)),
                ("fallback".into(), list(fallback)),
            ])
        };
        *scope_mut(&mut f, "files") = full(&["unknown include"]);
        run_check(&f).unwrap();
        *scope_mut(&mut f, "files") = full(&[]);

        assert!(run_check(&f).unwrap_err().contains("unexplained"));
    }

    #[test]
    fn missing_component() {
        let mut f = fixture();
        f.scopes.retain(|(name, _)| name != "panel");

        assert!(run_check(&f).unwrap_err().contains("panel"));
    }

    #[test]
    fn pretty_matches_python_indent_two() {
        let json = Json::parse(r#"{"a":[1,"x"],"b":{},"c":[]}"#).unwrap();
        let mut text = String::new();
        pretty(&json, 0, &mut text);

        assert_eq!(
            text,
            "{\n  \"a\": [\n    1,\n    \"x\"\n  ],\n  \"b\": {},\n  \"c\": []\n}"
        );
    }
}
