//! File name to MIME type through the shared MIME database's `globs2` files.

use super::dirs;
use std::{cmp::Reverse, collections::HashMap, fs, path::PathBuf};

/// One `globs2` line.
struct Rule {
    weight: u32,
    directory: usize,
    mime: Box<str>,
    pattern_len: usize,
}

impl Rule {
    /// Prefer higher weight, then longer patterns, then earlier XDG directories.
    fn rank(&self) -> (u32, usize, Reverse<usize>) {
        (self.weight, self.pattern_len, Reverse(self.directory))
    }
}

#[derive(Default)]
struct Index {
    literals: HashMap<Box<str>, Rule>,
    suffixes: HashMap<Box<str>, Rule>,
}

struct Glob {
    rule: Rule,
    pattern: Box<str>,
    case_sensitive: bool,
}

/// Glob rules from the installed MIME database, for typing files by name.
///
/// ```text
/// use stilra_desktop_entries::MimeGlobs;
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
    general: Vec<Glob>,
    suppressed: HashMap<Box<str>, usize>,
}

impl MimeGlobs {
    /// Read the default description from the installed shared MIME database.
    ///
    /// ```
    /// let description = stilra_desktop_entries::MimeGlobs::description("image/png");
    /// ```
    pub fn description(mime: &str) -> Option<String> {
        Self::installed_type(mime, |xml| {
            let comment = xml.split_once("<comment>")?.1.split_once("</comment>")?.0;
            Some(
                comment
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&"),
            )
        })
    }

    /// What `find` reads from the first installed `mime/TYPE/SUBTYPE.xml` that has it. A type
    /// that would name a file elsewhere is refused.
    pub(crate) fn installed_type<T>(mime: &str, find: impl Fn(&str) -> Option<T>) -> Option<T> {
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
            find(&xml)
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
        let lowercase;
        let folded = if file_name
            .bytes()
            .all(|b| b.is_ascii() && !b.is_ascii_uppercase())
        {
            file_name
        } else {
            lowercase = file_name.to_lowercase();
            &lowercase
        };

        // Dots may move when Unicode case expands. Visit exact matches before
        // folded ones within each group, keeping the first of equal ranks.
        let searches = [(file_name, &self.exact), (folded, &self.folded)];
        let literals = searches
            .into_iter()
            .filter_map(|(name, index)| index.literals.get(name));
        let suffixes = searches.into_iter().flat_map(|(name, index)| {
            name.match_indices('.')
                .filter_map(move |(dot, _)| index.suffixes.get(&name[dot + 1..]))
        });
        let general = self.general.iter().filter_map(|glob| {
            let name = if glob.case_sensitive {
                file_name
            } else {
                folded
            };
            wildcard_match(&glob.pattern, name).then_some(&glob.rule)
        });

        literals
            .chain(suffixes)
            .chain(general)
            .reduce(|best, rule| {
                if rule.rank() > best.rank() {
                    rule
                } else {
                    best
                }
            })
            .map(|rule| rule.mime.as_ref())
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

            if pattern == "__NOGLOBS__" {
                self.suppressed.entry(mime.into()).or_insert(directory);
                continue;
            }
            if self
                .suppressed
                .get(mime)
                .is_some_and(|from| *from < directory)
            {
                continue;
            }

            let rule = Rule {
                directory,
                weight: weight.parse().unwrap_or(50),
                mime: mime.into(),
                // Rank by the original pattern, even if folding expands it.
                pattern_len: pattern.len(),
            };
            self.insert(rule, pattern, flags.split(',').any(|flag| flag == "cs"));
        }
    }

    fn insert(&mut self, rule: Rule, pattern: &str, case_sensitive: bool) {
        let (key, index) = if case_sensitive {
            (pattern.to_owned(), &mut self.exact)
        } else {
            (pattern.to_lowercase(), &mut self.folded)
        };
        let is_wild = |text: &str| text.contains(['*', '?', '[']);

        if !is_wild(&key) {
            keep_best(&mut index.literals, key.into_boxed_str(), rule);
        } else if key.starts_with("*.") && !is_wild(&key[1..]) {
            keep_best(&mut index.suffixes, key[2..].into(), rule);
        } else {
            self.general.push(Glob {
                rule,
                pattern: key.into_boxed_str(),
                case_sensitive,
            });
        }
    }
}

/// Inserts `rule` unless the key already holds one that ranks at least as high.
fn keep_best(rules: &mut HashMap<Box<str>, Rule>, key: Box<str>, rule: Rule) {
    match rules.get(&key) {
        Some(existing) if existing.rank() >= rule.rank() => {}
        _ => {
            rules.insert(key, rule);
        }
    }
}

/// Match one bracket expression, leaving an unmatched opening bracket literal.
fn class(pattern: &mut std::str::Chars<'_>, ch: char) -> bool {
    let mut rest = pattern.clone();
    let inverted = rest.as_str().starts_with(['!', '^']);
    if inverted {
        rest.next();
    }
    let mut first = true;
    let mut matched = false;
    while let Some(start) = rest.next() {
        if start == ']' && !first {
            *pattern = rest;
            return matched != inverted;
        }
        first = false;
        if let Some(after) = rest.as_str().strip_prefix('-')
            && let Some(end) = after.chars().next().filter(|c| *c != ']')
        {
            rest.nth(1);
            matched |= (start..=end).contains(&ch);
        } else {
            matched |= start == ch;
        }
    }
    ch == '['
}

/// Glob match with stars, single-character wildcards and bracket expressions.
pub(crate) fn wildcard_match(pattern: &str, text: &str) -> bool {
    let mut pattern = pattern.chars();
    let mut text = text.chars();
    let mut backtrack = None;

    while !text.as_str().is_empty() {
        match pattern.next() {
            Some('*') => backtrack = Some((pattern.clone(), text.clone())),
            Some('?') => {
                text.next();
            }
            Some('[')
                if class(
                    &mut pattern,
                    text.clone().next().expect("the text is not empty"),
                ) =>
            {
                text.next();
            }
            Some(literal) if literal != '[' && text.next() == Some(literal) => {}
            _ => {
                let Some((suffix, resume)) = &mut backtrack else {
                    return false;
                };
                // Retry the suffix with the last star consuming one more scalar.
                resume.next();
                pattern = suffix.clone();
                text = resume.clone();
            }
        }
    }
    pattern.all(|c| c == '*')
}

#[test]
fn wildcard_backtracking_consumes_unicode_scalars_and_treats_brackets_literally() {
    assert!(wildcard_match("*é?*終", "aéé🙂終"));
    assert!(wildcard_match("??[*", "α🙂[tail"));
    assert!(!wildcard_match("??[*", "α🙂tail"));
    assert!(!wildcard_match("*?", ""));
    assert!(wildcard_match("**", ""));
    assert!(!wildcard_match("*é?", "aé"));
}

#[test]
fn folded_globs_keep_original_byte_rank_and_candidate_order() {
    let globs = MimeGlobs::parse(concat!(
        "50:folded/name:İ.txt\n",
        "50:exact/name:İ.TXT:cs\n",
        "50:folded/prefix:İ*\n",
        "50:literal/tie:İx\n",
        "50:suffix/plain:*.txt\n",
        "50:general/plain:?.txt\n",
        "80:general/exact:Α*?:cs\n",
        "70:general/folded:Α*?\n",
    ));

    assert_eq!(globs.lookup("İ.TXT"), Some("exact/name"));
    assert_eq!(globs.lookup("i\u{307}.TXT"), Some("folded/name"));
    assert_eq!(globs.lookup("İx"), Some("literal/tie"));
    assert_eq!(globs.lookup("x.TXT"), Some("suffix/plain"));
    assert_eq!(globs.lookup("Α🙂"), Some("general/exact"));
    assert_eq!(globs.lookup("α🙂"), Some("general/folded"));
}
