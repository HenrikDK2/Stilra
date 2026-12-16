//! Error convention: public functions of product crates do not return `Result<_, String>`.
//! `io::Result` at I/O edges, typed enums where callers match; `String` only for command-line
//! argument parsing. Existing offenders are counted per file in
//! tools/scripts/checks/baselines/error-result-baseline; a count may only go down.

use super::{is_product, rust_sources};
use crate::common::rx::re;
use crate::common::{Result, repo};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const BASELINE: &str = "tools/scripts/checks/baselines/error-result-baseline";

fn count_offenders(text: &str) -> usize {
    if !text.contains("String>") {
        return 0;
    }

    let signature = re(concat!(
        r"(?s)^pub\s+(?:const\s+|async\s+|unsafe\s+)*fn\s+\w+[^{;]*->\s*",
        r"(?:std::)?(?:result::)?Result<.*,\s*String\s*>\s*(?:where\b[^{;]*)?$"
    ));

    text.match_indices("pub ")
        .filter(|(start, _)| {
            let rest = &text[*start..];
            let end = rest.find(['{', ';']).unwrap_or(rest.len());

            signature.is_match(&rest[..end])
        })
        .count()
}

fn counts() -> Result<BTreeMap<String, usize>> {
    Ok(rust_sources(&["packages", "libs"])?
        .into_iter()
        .filter(|(name, _)| is_product(name))
        .map(|(name, text)| (name.clone(), count_offenders(text)))
        .filter(|(_, count)| *count > 0)
        .collect())
}

fn read_baseline() -> Result<BTreeMap<String, usize>> {
    let text = std::fs::read_to_string(repo::root().join(BASELINE))
        .map_err(|error| format!("{BASELINE}: {error}"))?;
    let mut baseline = BTreeMap::new();

    for line in text
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
    {
        let (count, path) = line
            .split_once(' ')
            .ok_or_else(|| format!("{BASELINE}: bad line {line:?}"))?;
        let count = count
            .parse()
            .map_err(|_| format!("{BASELINE}: bad count in {line:?}"))?;
        baseline.insert(path.to_string(), count);
    }

    Ok(baseline)
}

fn write_baseline(counts: &BTreeMap<String, usize>) -> Result<()> {
    let mut text = String::from(
        "# <count> <path>: public fns returning Result<_, String> before the rule. Only down.\n",
    );

    for (path, count) in counts {
        let _ = writeln!(text, "{count} {path}");
    }

    std::fs::write(repo::root().join(BASELINE), text)
        .map_err(|error| format!("{BASELINE}: {error}"))
}

fn problem(path: &str, now: usize, was: Option<usize>) -> Option<String> {
    match was {
        None => Some(format!(
            "{path}: {now} public fn(s) return Result<_, String>; use io::Result or a typed error"
        )),
        Some(before) if now > before => Some(format!(
            "{path}: {now} public fns return Result<_, String> (baseline {before}); never more"
        )),
        Some(before) if now < before => Some(format!(
            "{path}: now {now}, baseline {before}; lower it in {BASELINE} (--baseline)"
        )),
        Some(_) => None,
    }
}

pub fn check(update: bool) -> Result<Vec<String>> {
    let counts = counts()?;

    if update {
        write_baseline(&counts)?;
    }

    let baseline = read_baseline()?;
    let mut problems: Vec<String> = counts
        .iter()
        .filter_map(|(path, now)| problem(path, *now, baseline.get(path).copied()))
        .collect();

    for path in baseline.keys().filter(|path| !counts.contains_key(*path)) {
        problems.push(format!(
            "{path}: no offenders left; remove it from {BASELINE}"
        ));
    }

    if problems.is_empty() {
        println!(
            "error convention ok ({} Result<_, String> pub fns in {} files, baseline total)",
            counts.values().sum::<usize>(),
            counts.len()
        );
    }

    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::count_offenders;

    #[test]
    fn string_error_in_public_signature_is_counted_across_lines() {
        let text = concat!(
            "pub fn a() -> Result<u8, String> {\n}\n",
            "pub fn b(\n    n: u8,\n) -> Result<(), String> {\n}\n"
        );

        assert_eq!(count_offenders(text), 2);
    }

    #[test]
    fn private_fns_and_nested_string_generics_are_not_counted() {
        let text = concat!(
            "fn a() -> Result<u8, String> {\n}\n",
            "pub fn b() -> Result<HashMap<String, String>, Error> {\n}\n"
        );

        assert_eq!(count_offenders(text), 0);
    }
}
