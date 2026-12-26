//! Perf rules about work inside loops: allocation used as `&str`, invariant I/O, and a clone
//! made before a comparison that returns.

use super::perf::{Hit, in_loop, logical};
use super::perf_scan::{Scan, re};
use regex_lite::{Regex, escape};

const STR_USES: [&str; 8] = [
    ".as_str()",
    ".starts_with(",
    ".ends_with(",
    ".contains(",
    ".len()",
    ".is_empty()",
    ".as_ref()",
    ".eq(",
];

/// Whether every mention of `name` in `lines` only reads it as `&str`; false when there is none.
fn only_str(lines: &[String], name: &str) -> bool {
    let word = Regex::new(&format!(r"\b{}\b", escape(name))).expect("escaped name");
    let mut uses = 0;
    for line in lines {
        if re!(r"^\s*let\s+(?:mut\s+)?\w+\s*[:=]").is_match(line)
            && line.contains(&format!("let {name} "))
        {
            break;
        }
        for found in word.find_iter(line) {
            let (before, after) = (
                line[..found.start()].trim_end(),
                line[found.end()..].trim_start(),
            );
            let reads = (before.ends_with('&') && !before.ends_with("&&"))
                || before.ends_with("==")
                || before.ends_with("!=")
                || after.starts_with("==")
                || after.starts_with("!=")
                || STR_USES.iter().any(|s| after.starts_with(s));
            if !reads {
                return false;
            }
            uses += 1;
        }
    }
    uses > 0
}

fn allocations(scan: &Scan, out: &mut Vec<Hit>) {
    let binding = re!(r"^\s*let\s+(?:mut\s+)?([a-z_]\w*)\s*(?::[^=]+)?=\s*(.*);\s*$");
    let alloc = re!(
        r"^format!\(|\.(?:to_string|to_lowercase|to_uppercase|to_ascii_lowercase|to_ascii_uppercase)\(\)$"
    );
    let allocating = |line: &str| {
        line.contains("format!(")
            || [
                ".to_string()",
                ".to_lowercase()",
                ".to_uppercase()",
                ".to_ascii_lowercase()",
                ".to_ascii_uppercase()",
            ]
            .iter()
            .any(|k| line.contains(k))
    };
    for n in (0..scan.code.len()).filter(|&n| {
        scan.code[n].contains("let ") && !scan.frame[n].is_empty() && allocating(&scan.code[n])
    }) {
        let Some(c) = binding.captures(&scan.code[n]) else {
            continue;
        };
        let col = c.get(1).map_or(0, |m| m.start());
        let Some(frame) = in_loop(scan, n, col) else {
            continue;
        };
        if !alloc.is_match(c[2].trim()) {
            continue;
        }
        let end = scan.frames[frame].end.min(scan.code.len() - 1);
        if only_str(&scan.code[n + 1..=end.max(n)], &c[1]) {
            let problem = format!(
                "`{}` allocates a String on every iteration but is only read as &str",
                &c[1]
            );
            out.push(Hit::new(n, col, "perf-format-in-loop", problem, "reuse one buffer (clear, then push_str or write!) declared before the loop, or borrow the source"));
        }
    }
}

/// Text inside the parentheses that open at `open` (the byte after `(`), or the rest of the line.
fn args(text: &str, open: usize) -> &str {
    let mut depth = 1;
    for (i, c) in text[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return &text[open..open + i];
        }
    }
    &text[open..]
}

/// Receiver expression ending just before byte `end`.
fn receiver(text: &str, end: usize) -> &str {
    let mut depth = 0;
    for (i, c) in text[..end].char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' if depth == 0 => return &text[i + 1..end],
            '(' => depth -= 1,
            ' ' | ',' | '=' | '&' | ';' | '{' if depth == 0 => return &text[i + 1..end],
            _ => {}
        }
    }
    &text[..end]
}

fn invariant(scan: &Scan, frame: usize, expr: &str) -> bool {
    let frame = &scan.frames[frame];
    re!(r"[A-Za-z_]\w*(?:\.[A-Za-z_]\w*)*")
        .find_iter(expr)
        .all(|token| {
            let before = expr[..token.start()].chars().next_back();
            let after = expr[token.end()..].trim_start().chars().next();
            let head = token
                .as_str()
                .starts_with(|c: char| c.is_ascii_lowercase() || c == '_');
            if !head || matches!(before, Some(':' | '.' | '\'')) {
                return true;
            }
            let mut path: Vec<&str> = token.as_str().split('.').collect();
            if matches!(after, Some('(' | '!' | ':')) {
                path.pop();
            }
            !(1..=path.len()).any(|k| {
                let prefix = path[..k].join(".");
                frame.bound.contains(&prefix) || frame.varying.contains(&prefix)
            })
        })
}

/// A loop that sleeps or waits re-reads on purpose: the file changes between turns.
fn polling(scan: &Scan, frame: usize) -> bool {
    let f = &scan.frames[frame];
    let end = f.end.min(scan.code.len() - 1);
    scan.code[f.header..=end]
        .iter()
        .any(|l| l.contains("sleep(") || l.contains(".recv") || l.contains("wait("))
}

fn invariant_io(scan: &Scan, out: &mut Vec<Hit>) {
    let call = re!(r"\b(?:fs::(?:read\w*|canonicalize)|env::var(?:_os)?)\(|\.canonicalize\(\)");
    let starts = |n: usize| !scan.code[n].trim_start().starts_with('.');
    let needles = ["fs::", "env::var", ".canonicalize("];
    let mentions = |n: usize| {
        let lines = scan.code[n..].iter().enumerate();
        lines
            .take_while(|(k, l)| *k == 0 || l.trim_start().starts_with('.'))
            .any(|(_, l)| needles.iter().any(|k| l.contains(k)))
    };
    for n in (0..scan.code.len()).filter(|&n| starts(n) && !scan.frame[n].is_empty() && mentions(n))
    {
        let text = logical(scan, n);
        for found in call.find_iter(&text) {
            let Some(frame) = in_loop(scan, n, found.start()) else {
                continue;
            };
            if polling(scan, frame) {
                continue;
            }
            let expr = if found.as_str().starts_with('.') {
                receiver(&text, found.start())
            } else {
                args(&text, found.end())
            };
            if invariant(scan, frame, expr) {
                let problem = format!(
                    "`{}` runs on every iteration with arguments the loop never changes",
                    found.as_str().trim_matches(['.', '(', ')'])
                );
                out.push(Hit::new(
                    n,
                    found.start(),
                    "perf-loop-invariant-io",
                    problem,
                    "hoist the call above the loop and reuse the result",
                ));
            }
        }
    }
}

fn clones(scan: &Scan, out: &mut Vec<Hit>) {
    let binding = re!(r"^\s*let\s+(?:mut\s+)?([a-z_]\w*)\s*(?::[^=]+)?=\s*[^;]*\.clone\(\);\s*$");
    for n in (0..scan.code.len()).filter(|&n| scan.code[n].contains(".clone();")) {
        let Some(c) = binding.captures(&scan.code[n]) else {
            continue;
        };
        let name = escape(&c[1]);
        let window = scan.code[n + 1..scan.code.len().min(n + 4)].join(" ");
        let pattern =
            format!(r"\bif\s+(?:&?\*?{name}\s*==|[^{{]*==\s*&?\*?{name}\b)[^{{]*\{{\s*return\b");
        if Regex::new(&pattern).is_ok_and(|r| r.is_match(&window)) {
            let problem = format!("`{}` is cloned before a comparison that may return", &c[1]);
            out.push(Hit::new(
                n,
                0,
                "perf-clone-before-eq-return",
                problem,
                "compare by reference and clone only after the check passes",
            ));
        }
    }
}

pub fn rules(scan: &Scan, out: &mut Vec<Hit>) {
    allocations(scan, out);
    invariant_io(scan, out);
    clones(scan, out);
}
