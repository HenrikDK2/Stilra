//! `symbol`: the source of the definitions called NAME.

use crate::files::{has_word, scan_tree};
use crate::items::{Item, items};
use std::path::Path;

const MAX_LINES: usize = 120;
const MAX_DEFS: usize = 3;
const MAX_LISTED: usize = 8;

/// `name`, `Type::name` or `path/suffix.rs:name`.
pub struct Query<'a> {
    pub file: Option<&'a str>,
    pub parent: Option<&'a str>,
    pub name: &'a str,
}

impl<'a> Query<'a> {
    pub fn parse(spec: &'a str) -> Self {
        let (file, rest) = match spec.split_once(':') {
            Some((file, rest)) if Path::new(file).extension().is_some_and(|e| e == "rs") => {
                (Some(file), rest)
            }
            _ => (None, spec),
        };
        let (parent, name) = match rest.rsplit_once("::") {
            Some((parent, name)) => (parent.rsplit("::").next(), name),
            None => (None, rest),
        };
        Self { file, parent, name }
    }

    fn matches(&self, item: &Item) -> bool {
        item.name == self.name && self.parent.is_none_or(|p| item.parent == p)
    }

    fn matches_path(&self, path: &str) -> bool {
        self.file.is_none_or(|f| path.ends_with(f))
    }
}

struct Definition {
    path: String,
    item: Item,
    body: Vec<String>,
}

fn definitions(path: &str, text: &str, query: &Query) -> Vec<Definition> {
    let lines: Vec<&str> = text.lines().collect();
    items(text)
        .into_iter()
        .filter(|item| query.matches(item))
        .map(|item| {
            let end = item.end.min(lines.len()).min(item.start + MAX_LINES - 1);
            let body = lines
                .get(item.start - 1..end)
                .unwrap_or_default()
                .iter()
                .map(|l| (*l).to_string())
                .collect();
            Definition {
                path: path.to_string(),
                item,
                body,
            }
        })
        .collect()
}

fn place(def: &Definition) -> String {
    format!("{}:{}-{}", def.path, def.item.start, def.item.end)
}

fn owner(def: &Definition) -> String {
    if def.item.parent.is_empty() {
        String::new()
    } else {
        format!(" (in {})", def.item.parent)
    }
}

fn listed(label: &str, defs: &[&Definition]) -> String {
    let mut out: Vec<String> = defs.iter().take(MAX_LISTED).map(|d| place(d)).collect();
    if defs.len() > MAX_LISTED {
        out.push(format!("and {} more", defs.len() - MAX_LISTED));
    }
    format!("{label}: {}", out.join(", "))
}

fn render(defs: &[Definition]) -> String {
    // An `impl` block is listed, not printed, when the name also has a real definition.
    let (blocks, mut real): (Vec<&Definition>, Vec<&Definition>) =
        defs.iter().partition(|d| d.item.kind == "impl");
    let listed_impls = !real.is_empty();
    if !listed_impls {
        real.clone_from(&blocks);
    }
    real.sort_by_key(|d| d.item.test);
    let mut out = Vec::new();
    for def in real.iter().take(MAX_DEFS) {
        out.push(format!("{}{}", place(def), owner(def)));
        out.extend(def.body.iter().cloned());
        let next = def.item.start + def.body.len();
        if next <= def.item.end {
            out.push(format!(
                "cut: {} lines; rest is {}:{next}-{}",
                def.item.end + 1 - next,
                def.path,
                def.item.end
            ));
        }
    }
    if real.len() > MAX_DEFS {
        out.push(listed("not shown", &real[MAX_DEFS..]));
    }
    if listed_impls && !blocks.is_empty() {
        out.push(listed("impl blocks", &blocks));
    }
    out.join("\n")
}

/// Print the definitions of `spec`.
pub fn symbol(spec: &str) -> Result<(String, u8), String> {
    let query = Query::parse(spec);
    let defs: Vec<Definition> = scan_tree(
        &[":/*.rs"],
        |path| query.matches_path(path),
        |path, text| has_word(&text, query.name).then(|| definitions(path, &text, &query)),
    )?
    .into_iter()
    .flatten()
    .collect();
    if defs.is_empty() {
        let hint = format!("no definition of '{spec}'; try `peek find {}`", query.name);
        return Ok((hint, 1));
    }
    Ok((render(&defs), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_forms() {
        let q = Query::parse("src/a.rs:World::step");
        assert_eq!(
            (q.file, q.parent, q.name),
            (Some("src/a.rs"), Some("World"), "step")
        );
        let q = Query::parse("crate::world::step");
        assert_eq!((q.file, q.parent, q.name), (None, Some("world"), "step"));
        assert_eq!(Query::parse("step").parent, None);
    }
}
