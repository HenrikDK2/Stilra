//! File name to MIME type through the shared MIME database's `globs2` files.

use super::dirs;
use std::{collections::HashMap, fs, path::PathBuf};

/// One `globs2` line.
struct Rule {
    weight: u32,
    mime: String,
    pattern: String,
    case_sensitive: bool,
}

impl Rule {
    /// Ranks competing matches: weight first, then the longer (more specific) pattern.
    fn rank(&self) -> (u32, usize) {
        (self.weight, self.pattern.len())
    }
}

/// Glob rules from the installed MIME database, for typing files by name.
///
/// ```no_run
/// use stilra_desktop::MimeGlobs;
///
/// let globs = MimeGlobs::installed();
///
/// assert_eq!(globs.lookup("photo.PNG"), Some("image/png"));
/// assert_eq!(globs.lookup("Makefile"), Some("text/x-makefile"));
/// ```
#[derive(Default)]
pub struct MimeGlobs {
    /// Patterns without wildcards, keyed by lowercase name.
    literals: HashMap<String, Rule>,
    /// `*.ext` patterns, keyed by lowercase `ext` (may contain dots: `tar.gz`).
    suffixes: HashMap<String, Rule>,
    /// Everything else, matched one by one.
    general: Vec<Rule>,
}

impl MimeGlobs {
    /// Read the default description from the installed shared MIME database.
    ///
    /// ```
    /// let description = stilra_desktop::MimeGlobs::description("image/png");
    /// ```
    pub fn description(mime: &str) -> Option<String> {
        let (kind, subtype) = mime.split_once('/')?;

        if [kind, subtype]
            .iter()
            .any(|part| part.is_empty() || *part == "." || *part == "..")
            || subtype.contains('/')
        {
            return None;
        }

        dirs::mime_dirs().into_iter().find_map(|dir| {
            let xml = fs::read_to_string(dir.join(kind).join(format!("{subtype}.xml"))).ok()?;
            let comment = xml.split_once("<comment>")?.1.split_once("</comment>")?.0;
            Some(
                comment
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&"),
            )
        })
    }

    /// Reads `mime/globs2` from the XDG data directories; earlier directories win ties.
    pub fn installed() -> Self {
        Self::from_dirs(&dirs::mime_dirs())
    }

    /// Reads `globs2` below each of `dirs`, highest priority first.
    pub fn from_dirs(dirs: &[PathBuf]) -> Self {
        let mut globs = Self::default();

        for dir in dirs {
            if let Ok(text) = fs::read_to_string(dir.join("globs2")) {
                globs.add(&text);
            }
        }

        globs
    }

    /// Parses `globs2` text: `weight:mime/type:glob[:flags]` lines.
    ///
    /// A rule never replaces an equal-ranked earlier one.
    pub fn parse(text: &str) -> Self {
        let mut globs = Self::default();
        globs.add(text);

        globs
    }

    /// The MIME type of `file_name` (no directory part).
    ///
    /// Highest weight wins, then the longest matching glob.
    pub fn lookup(&self, file_name: &str) -> Option<&str> {
        let lowercase = file_name.to_lowercase();
        let mut candidates: Vec<&Rule> = Vec::new();

        let literal = self.literals.get(&lowercase);

        if let Some(rule) = literal.filter(|rule| !rule.case_sensitive || rule.pattern == file_name)
        {
            candidates.push(rule);
        }

        for (dot, _) in lowercase.match_indices('.') {
            let Some(rule) = self.suffixes.get(&lowercase[dot + 1..]) else {
                continue;
            };

            if !rule.case_sensitive || file_name.ends_with(&rule.pattern[1..]) {
                candidates.push(rule);
            }
        }

        for rule in &self.general {
            let is_match = if rule.case_sensitive {
                wildcard_match(&rule.pattern, file_name)
            } else {
                wildcard_match(&rule.pattern.to_lowercase(), &lowercase)
            };

            if is_match {
                candidates.push(rule);
            }
        }

        // The first of equal ranks wins: literals, then suffixes, then globs.
        candidates
            .into_iter()
            .reduce(|best, rule| {
                if rule.rank() > best.rank() {
                    rule
                } else {
                    best
                }
            })
            .map(|rule| rule.mime.as_str())
    }

    fn add(&mut self, text: &str) {
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let mut fields = line.splitn(4, ':');
            let (Some(weight), Some(mime), Some(pattern)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let flags = fields.next().unwrap_or_default();

            if pattern.is_empty() || mime == "__NOGLOBS__" {
                continue;
            }

            self.insert(Rule {
                weight: weight.parse().unwrap_or(50),
                mime: mime.to_owned(),
                pattern: pattern.to_owned(),
                case_sensitive: flags.split(',').any(|flag| flag == "cs"),
            });
        }
    }

    fn insert(&mut self, rule: Rule) {
        let lowercase = rule.pattern.to_lowercase();
        let is_wild = |text: &str| text.contains(['*', '?', '[']);

        if !is_wild(&lowercase) {
            keep_best(&mut self.literals, lowercase, rule);
        } else if lowercase.starts_with("*.") && !is_wild(&lowercase[1..]) {
            keep_best(&mut self.suffixes, lowercase[2..].to_owned(), rule);
        } else {
            self.general.push(rule);
        }
    }
}

/// Inserts `rule` unless the key already holds one that ranks at least as high.
fn keep_best(rules: &mut HashMap<String, Rule>, key: String, rule: Rule) {
    match rules.get(&key) {
        Some(existing) if existing.rank() >= rule.rank() => {}
        _ => {
            rules.insert(key, rule);
        }
    }
}

/// Glob match with `*` and `?`; every other character, `[` included, is literal.
pub(crate) fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut at_pattern, mut at_text) = (0, 0);
    let mut backtrack: Option<(usize, usize)> = None;

    while at_text < text.len() {
        match pattern.get(at_pattern) {
            Some('*') => {
                backtrack = Some((at_pattern, at_text));
                at_pattern += 1;
            }
            Some(&character) if character == '?' || character == text[at_text] => {
                at_pattern += 1;
                at_text += 1;
            }
            _ => match backtrack {
                Some((star, resume)) => {
                    backtrack = Some((star, resume + 1));
                    at_pattern = star + 1;
                    at_text = resume + 1;
                }
                None => return false,
            },
        }
    }

    pattern[at_pattern..]
        .iter()
        .all(|&character| character == '*')
}
