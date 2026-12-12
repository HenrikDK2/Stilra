//! File name to MIME type through the shared MIME database's `globs2` files.

use super::dirs;
use std::{cmp::Reverse, collections::HashMap, fs, path::PathBuf};

/// One `globs2` line.
struct Rule {
    weight: u32,
    directory: usize,
    mime: String,
    pattern: String,
    case_sensitive: bool,
}

impl Rule {
    /// Prefer higher weight, then longer patterns, then earlier XDG directories.
    fn rank(&self) -> (u32, usize, Reverse<usize>) {
        (self.weight, self.pattern.len(), Reverse(self.directory))
    }
}

#[derive(Default)]
struct Index {
    literals: HashMap<String, Rule>,
    suffixes: HashMap<String, Rule>,
}

/// Glob rules from the installed MIME database, for typing files by name.
///
/// ```text
/// use stilra_desktop::MimeGlobs;
///
/// let globs = MimeGlobs::installed();
///
/// assert_eq!(globs.lookup("photo.PNG"), Some("image/png"));
/// assert_eq!(globs.lookup("Makefile"), Some("text/x-makefile"));
/// ```
#[derive(Default)]
pub struct MimeGlobs {
    /// Keep patterns such as *.C and *.c distinct when case matters.
    exact: Index,
    folded: Index,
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

        for (directory, dir) in dirs.iter().enumerate() {
            if let Ok(text) = fs::read_to_string(dir.join("globs2")) {
                globs.add(&text, directory);
            }
        }

        globs
    }

    /// Parses `globs2` text: `weight:mime/type:glob[:flags]` lines.
    ///
    /// Equal-ranked duplicates of the same pattern keep their first definition.
    pub fn parse(text: &str) -> Self {
        let mut globs = Self::default();
        globs.add(text, 0);

        globs
    }

    /// The MIME type of `file_name` (no directory part).
    ///
    /// Highest weight wins, then the longest matching glob.
    pub fn lookup(&self, file_name: &str) -> Option<&str> {
        let lowercase = file_name.to_lowercase();
        let mut candidates: Vec<&Rule> = Vec::new();

        // Try the case-sensitive spelling before an equal-ranked fallback
        // in the same directory. Dots may move when Unicode case expands.
        let searches = [(file_name, &self.exact), (lowercase.as_str(), &self.folded)];
        for (name, index) in searches {
            candidates.extend(index.literals.get(name));
        }
        for (name, index) in searches {
            for (dot, _) in name.match_indices('.') {
                candidates.extend(index.suffixes.get(&name[dot + 1..]));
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

    fn add(&mut self, text: &str, directory: usize) {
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
                directory,
                weight: weight.parse().unwrap_or(50),
                mime: mime.to_owned(),
                pattern: pattern.to_owned(),
                case_sensitive: flags.split(',').any(|flag| flag == "cs"),
            });
        }
    }

    fn insert(&mut self, rule: Rule) {
        let (key, index) = if rule.case_sensitive {
            (rule.pattern.clone(), &mut self.exact)
        } else {
            (rule.pattern.to_lowercase(), &mut self.folded)
        };
        let is_wild = |text: &str| text.contains(['*', '?', '[']);

        if !is_wild(&key) {
            keep_best(&mut index.literals, key, rule);
        } else if key.starts_with("*.") && !is_wild(&key[1..]) {
            keep_best(&mut index.suffixes, key[2..].to_owned(), rule);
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
