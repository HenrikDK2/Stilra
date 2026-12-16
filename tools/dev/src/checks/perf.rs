//! Fail on common performance anti-patterns and name the fix. Each finding is
//! `FILE:LINE perf-id: problem. Fix: ...`. A reviewed exception carries `// perf-ok: reason` on the
//! line, in the comment block above it, or above the statement or loop that holds it.
//! Rules here: stable sorts of primitives, linear dedupe and linear lookups in loops.
//! Loop allocation, loop I/O and clone-before-compare rules are in `perf_loops`.

use super::perf_decl::{Decls, collect};
use super::perf_loops;
use super::perf_scan::{Scan, re, scan};
use super::report::finding;
use crate::common::{Result, finish, process, repo};
use std::process::ExitCode;

const DOC: &str = "docs/agents/PERFORMANCE.md#static-check";

pub struct Hit {
    pub line: usize,
    pub col: usize,
    pub id: &'static str,
    pub problem: String,
    pub fix: &'static str,
}

impl Hit {
    pub fn new(
        line: usize,
        col: usize,
        id: &'static str,
        problem: String,
        fix: &'static str,
    ) -> Self {
        Self {
            line,
            col,
            id,
            problem,
            fix,
        }
    }
}

pub fn last_ident(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Logical line `n`: the line plus the continuation lines that start with `.`.
pub fn logical(scan: &Scan, n: usize) -> String {
    let mut text = scan.code[n].clone();
    for next in scan.code[n + 1..]
        .iter()
        .take_while(|l| l.trim_start().starts_with('.'))
    {
        text.push_str(next.trim());
    }
    text
}

/// Line `n` and the next lines joined into one text (`.` continuations without a separator).
/// Only matches that start within line `n` belong to it.
pub fn window(scan: &Scan, n: usize) -> String {
    let mut text = scan.code[n].clone();
    for next in scan.code[n + 1..scan.test_from.max(n + 1).min(n + 9)].iter() {
        if !next.trim_start().starts_with('.') {
            text.push(' ');
        }
        text.push_str(next.trim());
    }
    text
}

pub fn in_loop(scan: &Scan, line: usize, col: usize) -> Option<usize> {
    let row = &scan.frame[line];
    row.get(col.min(row.len().saturating_sub(1)))
        .copied()
        .flatten()
}

/// Names bound by any loop around the position.
pub fn bound_around(scan: &Scan, line: usize, col: usize, name: &str) -> bool {
    let mut id = in_loop(scan, line, col);
    while let Some(current) = id {
        if scan.frames[current].bound.contains(name) {
            return true;
        }
        id = scan.frames[current].parent;
    }
    false
}

fn marked(raw: &[String], n: usize) -> bool {
    if raw[n].contains("perf-ok:") {
        return true;
    }
    raw[..n]
        .iter()
        .rev()
        .take_while(|l| {
            let l = l.trim_start();
            l.starts_with("//") || l.starts_with("#[")
        })
        .any(|l| l.contains("perf-ok:"))
}

fn excused(scan: &Scan, hit: &Hit) -> bool {
    let header = in_loop(scan, hit.line, hit.col).map(|id| scan.frames[id].header);
    [Some(hit.line), Some(scan.stmt[hit.line]), header]
        .into_iter()
        .flatten()
        .any(|n| marked(&scan.raw, n))
}

fn sorts(scan: &Scan, decls: &Decls, out: &mut Vec<Hit>) {
    for (n, line) in scan
        .code
        .iter()
        .enumerate()
        .take(scan.test_from)
        .filter(|(_, l)| l.contains(".sort"))
    {
        if let Some(c) = re!(r"([A-Za-z_][\w.]*)\.sort\(\)").captures(line) {
            let name = last_ident(&c[1]);
            if decls.primitive(name) {
                let problem =
                    format!("`{name}.sort()` on primitive elements uses the stable merge sort");
                out.push(Hit::new(
                    n,
                    c.get(0).map_or(0, |m| m.start()),
                    "perf-sort-stable",
                    problem,
                    "sort_unstable()",
                ));
            }
        }
        let by = re!(
            r"([A-Za-z_][\w.]*)\.sort_by\(\|&?(\w+),\s*&?(\w+)\|\s*&?(\w+)\.(cmp|total_cmp|partial_cmp)\(&?(\w+)\)(\.unwrap\(\))?\)"
        );
        if let Some(c) = by.captures(line) {
            let (name, args) = (last_ident(&c[1]), [&c[2], &c[3]]);
            let crossed = args.contains(&&c[4]) && args.contains(&&c[6]) && c[4] != c[6];
            let fits = match &c[5] {
                "total_cmp" => true,
                "cmp" => decls.primitive(name),
                _ => decls.float(name) && c.get(7).is_some(),
            };
            if crossed && fits {
                let problem = format!(
                    "`{name}.sort_by` compares whole primitive elements with the stable merge sort"
                );
                out.push(Hit::new(
                    n,
                    c.get(0).map_or(0, |m| m.start()),
                    "perf-sort-stable",
                    problem,
                    "sort_unstable_by (equal primitives are indistinguishable)",
                ));
            }
        }
    }
}

/// `if !v.contains(..)` then `v.push(` in a loop; returns the lines flagged.
fn dedupes(scan: &Scan, decls: &Decls, out: &mut Vec<Hit>) -> Vec<usize> {
    let mut lines = Vec::new();
    for n in (0..scan.test_from).filter(|&n| scan.code[n].contains("if !")) {
        let text = window(scan, n);
        let Some(c) = re!(r"\bif\s+!\s*([A-Za-z_][\w.]*)\s*\.(?:contains\(|iter\(\)\s*\.any\()")
            .captures(&text)
        else {
            continue;
        };
        let (name, col) = (last_ident(&c[1]), c.get(0).map_or(0, |m| m.start()));
        // perf-ok: one short string per statement
        let pushed = format!(r"\b{}\.push\(", regex_lite::escape(name));
        let window = scan.code[n..scan.test_from.min(n + 5)].join(" ");
        let loops = in_loop(scan, n, col).is_some() && !bound_around(scan, n, col, name);
        if loops
            && decls.maybe_vec(name)
            && regex_lite::Regex::new(&pushed).is_ok_and(|r| r.is_match(&window))
        {
            let problem =
                format!("`{name}` is scanned linearly before every push, so the loop is quadratic");
            out.push(Hit::new(
                n,
                col,
                "perf-linear-dedupe",
                problem,
                "keep a HashSet `seen` and test `seen.insert(key)`",
            ));
            lines.push(n);
        }
    }
    lines
}

fn lookups(scan: &Scan, decls: &Decls, skip: &[usize], out: &mut Vec<Hit>) {
    let found = re!(r"([A-Za-z_][\w.]*)\.(contains\(|iter\(\)\s*\.(?:find|position|any)\()");
    for n in (0..scan.test_from)
        // perf-ok: skip list holds a few names
        .filter(|n| !skip.contains(n) && scan.frame[*n].iter().any(Option::is_some))
    {
        let text = window(scan, n);
        for c in found
            .captures_iter(&text)
            .filter(|c| c.get(0).is_some_and(|m| m.start() < scan.code[n].len()))
        {
            let (name, col) = (last_ident(&c[1]), c.get(0).map_or(0, |m| m.start()));
            let tail = c.get(2).map_or(0, |m| m.end());
            let by_key = c[2].starts_with("contains") || searches_by_key(&text[tail..]);
            if by_key
                && in_loop(scan, n, col).is_some()
                && decls.is_vec(name)
                && !bound_around(scan, n, col, name)
            {
                let problem = format!("`{name}` (a Vec) is searched linearly inside a loop");
                out.push(Hit::new(
                    n,
                    col,
                    "perf-linear-lookup-in-loop",
                    problem,
                    "index it once into a HashMap or HashSet before the loop",
                ));
            }
        }
    }
}

/// Whether the closure that follows (up to its closing parenthesis) compares for equality.
fn searches_by_key(rest: &str) -> bool {
    let mut depth = 1;
    let end = rest.char_indices().find(|&(_, c)| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth == 0
    });
    let body = &rest[..end.map_or(rest.len(), |(i, _)| i)];
    ["==", ".eq(", "eq_ignore_ascii_case"]
        .iter()
        .any(|op| body.contains(op))
}

/// Findings of one source file, before `perf-ok` filtering.
pub fn rules(source: &str) -> (Scan, Vec<Hit>) {
    let scan = scan(source);
    let decls = collect(&scan.code[..scan.test_from]);
    let mut hits = Vec::new();
    sorts(&scan, &decls, &mut hits);
    let deduped = dedupes(&scan, &decls, &mut hits);
    lookups(&scan, &decls, &deduped, &mut hits);
    perf_loops::rules(&scan, &mut hits);
    hits.retain(|hit| !excused(&scan, hit));
    hits.sort_by_key(|hit| (hit.line, hit.id));
    (scan, hits)
}

fn sources() -> Result<Vec<String>> {
    let listing = process::stdout(
        "git",
        &[
            "ls-files",
            "--",
            "libs/**/*.rs",
            "packages/**/*.rs",
            "tools/**/*.rs",
        ],
    )?;
    Ok(String::from_utf8_lossy(&listing)
        .lines()
        .filter(|p| {
            !["/tests/", "/benches/", "/examples/"]
                .iter()
                .any(|d| p.contains(d))
        })
        .filter(|p| !p.rsplit('/').next().unwrap_or(p).contains("test"))
        .map(str::to_string)
        .collect())
}

fn scan_files(paths: &[String]) -> Vec<String> {
    let mut issues = Vec::new();
    for path in paths {
        let Ok(source) = std::fs::read_to_string(repo::root().join(path)) else {
            continue;
        };
        for hit in rules(&source).1 {
            // perf-ok: one short name per hit
            let place = format!("{path}:{}", hit.line + 1);
            issues.push(finding(&place, hit.id, &hit.problem, hit.fix, DOC));
        }
    }
    issues
}

pub fn check() -> Result<()> {
    let paths = sources()?;
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let size = paths.len().div_ceil(workers).max(1);
    let mut issues = Vec::new();
    std::thread::scope(|scope| {
        let jobs: Vec<_> = paths
            .chunks(size)
            .map(|chunk| scope.spawn(|| scan_files(chunk)))
            .collect();
        for job in jobs {
            issues.extend(job.join().unwrap_or_default());
        }
    });
    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues.join("\n"))
    }
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}
