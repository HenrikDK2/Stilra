//! Every relative path literal in a `.nix` file names a file or directory of the repository.
//!
//! Nix resolves such a literal only when the option that reads it is evaluated, so a moved
//! source breaks a user's evaluation, not the build. Comments and string text are skipped;
//! code inside `${ }` is read. A path continued by `${ }` is dynamic and skipped too.

use crate::common::{Result, process, repo};
use std::path::Path;

enum Mode {
    Code(usize),
    Quoted,
    Indented,
}

fn is_path(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"._+-/".contains(&byte)
}

/// `(line, path)` of each `./` or `../` literal in `text`.
fn literals(text: &str) -> Vec<(usize, &str)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut modes = vec![Mode::Code(0)];
    let mut at = 0;

    while at < bytes.len() {
        let rest = &bytes[at..];
        let mut step = 1;
        let nested = modes.len() > 1;

        match modes.last_mut() {
            Some(Mode::Quoted) if rest[0] == b'\\' => step = 2,
            Some(Mode::Quoted) if rest[0] == b'"' => drop(modes.pop()),
            Some(Mode::Indented) if rest.starts_with(b"''") => match rest.get(2) {
                Some(b'\'' | b'$') => step = 3,
                Some(b'\\') => step = 4,
                _ => {
                    modes.pop();
                    step = 2;
                }
            },
            Some(Mode::Quoted | Mode::Indented) if rest.starts_with(b"$$") => step = 2,
            Some(Mode::Quoted | Mode::Indented) if rest.starts_with(b"${") => {
                modes.push(Mode::Code(0));
                step = 2;
            }
            Some(Mode::Code(braces)) => match rest[0] {
                b'#' => step = rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len()),
                b'/' if rest.starts_with(b"/*") => {
                    let end = rest.windows(2).position(|pair| pair == b"*/");
                    step = end.map_or(rest.len(), |end| end + 2);
                }
                b'"' => modes.push(Mode::Quoted),
                b'\'' if rest.starts_with(b"''") => {
                    modes.push(Mode::Indented);
                    step = 2;
                }
                b'{' => *braces += 1,
                b'}' if *braces > 0 => *braces -= 1,
                b'}' if nested => drop(modes.pop()),
                byte if is_path(byte) => {
                    step = rest.iter().take_while(|b| is_path(**b)).count();
                    let word = &text[at..at + step];
                    let relative = word.starts_with("./") || word.starts_with("../");

                    if relative && !rest[step..].starts_with(b"${") {
                        let line = 1 + bytes[..at].iter().filter(|b| **b == b'\n').count();
                        found.push((line, word));
                    }
                }
                _ => {}
            },
            _ => {}
        }

        at += step;
    }

    found
}

/// One line per literal of `files` under `root` that names nothing.
fn missing(root: &Path, files: &[&str]) -> Result<Vec<String>> {
    let mut issues = Vec::new();

    for file in files {
        let path = root.join(file);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{file}: {e}"))?;
        let directory = path.parent().unwrap_or(root);

        for (line, literal) in literals(&text) {
            if !directory.join(literal).exists() {
                issues.push(format!("{file}:{line}: path {literal} does not exist"));
            }
        }
    }

    Ok(issues)
}

/// The missing paths of every `.nix` file of the repository.
pub fn check() -> Result<Vec<String>> {
    let listed = process::stdout(
        "git",
        &["ls-files", "-z", "-co", "--exclude-standard", "--", "*.nix"],
    )?;
    let listed = String::from_utf8_lossy(&listed);
    let files: Vec<&str> = listed.split_terminator('\0').collect();

    missing(repo::root(), &files)
}

#[cfg(test)]
mod tests {
    use super::literals;

    #[test]
    fn only_path_literals_in_code_are_read() {
        let text = r#"
# ./comment
/* ./block */
{ a = ./a.nix; b = [ ../b ]; c = "./quoted"; d = ./d/${name};
  e = ''
    find . -path ./target ''${./escaped} $${./literal}
    cat ${../../e.conf}
  '';
  f = "${./f}"; g = x.../y; }
"#;

        assert_eq!(
            literals(text),
            [(4, "./a.nix"), (4, "../b"), (7, "../../e.conf"), (9, "./f")]
        );
    }
}
