//! Markdown headings and the `section` command.

use crate::files::{read, short};

const MAX_LINES: usize = 150;
const MAX_HEADINGS: usize = 30;

#[derive(Debug, PartialEq)]
pub struct Heading {
    pub level: usize,
    pub title: String,
    pub line: usize,
    /// Last line of the section, subsections included.
    pub end: usize,
}

fn parse_heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|&b| b == b'#').count();
    let rest = &line[level..];
    if !(1..=6).contains(&level) || !rest.starts_with([' ', '\t']) {
        return None;
    }
    Some((level, rest.trim().trim_end_matches('#').trim_end()))
}

/// The fence marker a line opens or closes.
fn fence(line: &str) -> Option<&str> {
    let line = line.trim_start();
    ["```", "~~~"]
        .into_iter()
        .find(|mark| line.starts_with(mark))
}

/// Headings outside code fences.
pub fn headings(text: &str) -> Vec<Heading> {
    let mut found: Vec<Heading> = Vec::new();
    let mut open: Option<&str> = None;
    let mut total = 0;
    for (at, line) in text.lines().enumerate() {
        total = at + 1;
        if let Some(mark) = fence(line) {
            match open {
                None => open = Some(mark),
                Some(current) if current == mark => open = None,
                Some(_) => {}
            }
        } else if open.is_none()
            && let Some((level, title)) = parse_heading(line)
        {
            found.push(Heading {
                level,
                title: title.to_string(),
                line: at + 1,
                end: 0,
            });
        }
    }
    for at in 0..found.len() {
        let next = found[at + 1..].iter().find(|h| h.level <= found[at].level);
        found[at].end = next.map_or(total, |h| h.line - 1);
    }
    found
}

fn listing(path: &str, all: &[Heading]) -> String {
    let mut out: Vec<String> = all
        .iter()
        .take(MAX_HEADINGS)
        .map(|h| {
            let indent = "  ".repeat(h.level - 1);
            format!("{path}:{}-{} {indent}{}", h.line, h.end, h.title)
        })
        .collect();
    if all.len() > MAX_HEADINGS {
        out.push(format!("cut: {} more headings", all.len() - MAX_HEADINGS));
    }
    out.join("\n")
}

/// The section of `path` whose heading equals, or else contains, `want`.
pub fn section(path: &str, want: &str) -> Result<(String, u8), String> {
    let text = read(path)?.ok_or_else(|| format!("no file {path}"))?;
    let all = headings(&text);
    let want_lower = want.trim_start_matches('#').trim().to_lowercase();
    let exact: Vec<&Heading> = all
        .iter()
        .filter(|h| h.title.to_lowercase() == want_lower)
        .collect();
    let matches = if exact.is_empty() {
        all.iter()
            .filter(|h| h.title.to_lowercase().contains(&want_lower))
            .collect()
    } else {
        exact
    };
    let Some(found) = matches.first() else {
        let list = listing(path, &all);
        return Ok((
            format!("no heading '{want}' in {path}; headings:\n{list}"),
            1,
        ));
    };
    let lines: Vec<&str> = text.lines().collect();
    let last = found.end.min(found.line + MAX_LINES - 1);
    let mut out = vec![format!("{path}:{}-{}", found.line, found.end)];
    out.extend(lines[found.line - 1..last].iter().map(|l| (*l).to_string()));
    if last < found.end {
        out.push(format!(
            "cut: {} lines; rest is {path}:{}-{}",
            found.end - last,
            last + 1,
            found.end
        ));
    }
    for other in matches.iter().skip(1).take(5) {
        out.push(format!(
            "also matches: {path}:{} {}",
            other.line,
            short(&other.title, 60)
        ));
    }
    Ok((out.join("\n"), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fences_hide_hashes_and_sections_nest() {
        let text = "# A\n```sh\n# not a heading\n```\n## B ##\nb\n# C\n#no\n";
        let found: Vec<_> = headings(text)
            .into_iter()
            .map(|h| (h.title, h.line, h.end))
            .collect();
        assert_eq!(
            found,
            [("A".into(), 1, 6), ("B".into(), 5, 6), ("C".into(), 7, 8)]
        );
    }

    #[test]
    fn unclosed_fence_hides_the_rest() {
        assert_eq!(headings("# A\n```\n# B\n").len(), 1);
        assert_eq!(headings(""), []);
    }
}
