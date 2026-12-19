//! `bin/diff [BASE] FILE`: one file's changes since the merge base, capped.

use crate::Outcome;
use std::path::Path;
use std::process::Command;

/// Most diff lines shown.
const MAX_LINES: usize = 200;

/// The first `max` lines of `text`; a note says how many were cut and how to see them.
pub fn cap(text: &str, max: usize, file: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: String = lines.iter().take(max).flat_map(|l| [*l, "\n"]).collect();
    if lines.len() > max {
        crate::sayln!(
            out,
            "cut: {} lines; rest: git diff -- {file} | tail -n {}",
            lines.len() - max,
            lines.len() - max
        );
    }
    out
}

/// `[BASE] FILE`; when `BASE` is omitted, defaults via [`crate::changed::default_base`].
pub fn parse(args: &[String]) -> Result<(Option<&str>, &str), String> {
    match args {
        [file] => Ok((None, file)),
        [base, file] => Ok((Some(base), file)),
        _ => Err("usage: bin/diff [BASE] FILE".to_string()),
    }
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        let error = String::from_utf8_lossy(&out.stderr);
        return Err(format!("git {}: {}", args.join(" "), error.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn main(args: &[String], out: &mut String) -> Outcome {
    let (base, file) = parse(args)?;
    let root = crate::root()?;
    let base = base.unwrap_or_else(|| crate::changed::default_base(&root));
    let fork = git(&root, &["merge-base", base, "HEAD"])?;
    let diff = git(
        &root,
        &[
            "diff",
            "--no-ext-diff",
            "--no-color",
            fork.trim(),
            "--",
            file,
        ],
    )?;
    if diff.is_empty() {
        crate::sayln!(out, "no differences in {file} since {base}");
        return Ok(0);
    }
    out.push_str(&cap(&diff, MAX_LINES, file));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn short_text_is_whole() {
        assert_eq!(cap("a\nb\n", 2, "f"), "a\nb\n");
    }

    #[test]
    fn long_text_is_cut_and_counted() {
        let text = (0..205)
            .map(|n| format!("l{n}\n"))
            .collect::<Vec<_>>()
            .concat();
        let out = cap(&text, 200, "f.rs");
        assert_eq!(out.lines().count(), 201);
        assert!(
            out.ends_with("cut: 5 lines; rest: git diff -- f.rs | tail -n 5\n"),
            "{out}"
        );
        assert!(out.contains("l199\n") && !out.contains("l200\n"));
    }

    #[test]
    fn base_is_optional() {
        assert_eq!(parse(&words("f.rs")), Ok((None, "f.rs")));
        assert_eq!(parse(&words("HEAD~1 f.rs")), Ok((Some("HEAD~1"), "f.rs")));
        assert!(parse(&[]).is_err());
        assert!(parse(&words("a b c")).is_err());
    }
}
