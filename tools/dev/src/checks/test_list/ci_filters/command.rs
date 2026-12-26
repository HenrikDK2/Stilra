//! The `cargo nextest run` commands in the shell text of a workflow.

use super::Test;

const RUN: &str = "cargo nextest run";

#[derive(Default)]
pub struct Command {
    /// Line of the workflow it starts on, from 1.
    pub line: usize,
    pub filter: Option<String>,
    /// Empty when the command names no packages explicitly.
    packages: Vec<String>,
    /// `lib`, `bin NAME`, `test NAME`; empty selects every program.
    targets: Vec<String>,
    ignored: Ignored,
    pub problem: Option<String>,
}

#[derive(Default)]
enum Ignored {
    #[default]
    Default,
    All,
    Only,
}

fn interpolated(word: &str) -> bool {
    word.as_bytes().windows(2).any(|pair| {
        pair[0] == b'$'
            && (pair[1].is_ascii_alphanumeric() || matches!(pair[1], b'_' | b'(' | b'{'))
    })
}

fn selection(value: Option<String>, flag: &str) -> Result<String, String> {
    value
        .filter(|value| !interpolated(value))
        .ok_or_else(|| format!("cannot resolve {flag} in nextest selection"))
}

impl Command {
    pub fn selects(&self, test: &Test) -> bool {
        let target = || match test.kind.as_str() {
            "lib" | "proc-macro" => "lib".to_owned(),
            kind => format!("{kind} {}", test.binary),
        };

        (self.packages.is_empty() || self.packages.contains(&test.package))
            && (self.targets.is_empty() || self.targets.contains(&target()))
            && match self.ignored {
                Ignored::Default => !test.ignored,
                Ignored::All => true,
                Ignored::Only => test.ignored,
            }
    }

    fn parse(line: usize, words: Vec<String>) -> Self {
        let mut command = Self {
            line,
            ..Self::default()
        };
        let mut words = words.into_iter();
        let mut filters = Vec::new();

        while let Some(word) = words.next() {
            let (flag, inline) = word
                .split_once('=')
                .map_or((word.as_str(), None), |(key, value)| {
                    (key, Some(value.to_owned()))
                });
            let value = || inline.or_else(|| words.next());
            let check = match flag {
                "-p" | "--package" => {
                    selection(value(), flag).map(|name| command.packages.push(name))
                }
                "-E" | "--filterset" | "--expr" => {
                    selection(value(), flag).map(|value| filters.push(value))
                }
                "--lib" => {
                    command.targets.push("lib".into());
                    Ok(())
                }
                "--bin" | "--test" => selection(value(), flag)
                    .map(|name| command.targets.push(format!("{} {name}", &flag[2..]))),
                "--run-ignored" => match value().as_deref() {
                    Some("all") => {
                        command.ignored = Ignored::All;
                        Ok(())
                    }
                    Some("only") => {
                        command.ignored = Ignored::Only;
                        Ok(())
                    }
                    Some("default") => {
                        command.ignored = Ignored::Default;
                        Ok(())
                    }
                    _ => Err("cannot resolve --run-ignored in nextest selection".into()),
                },
                "--features" | "-F" | "--success-output" | "-j" => {
                    drop(value());
                    Ok(())
                }
                "--" => break,
                _ if interpolated(&word) => {
                    Err("cannot resolve interpolated nextest arguments".into())
                }
                _ => Ok(()),
            };

            if let Err(error) = check {
                command.problem.get_or_insert(error);
            }
        }

        if filters.len() == 1 {
            command.filter = filters.pop();
        } else if !filters.is_empty() {
            let joined = filters
                .into_iter()
                .map(|filter| format!("({filter})"))
                .collect::<Vec<_>>();
            command.filter = Some(joined.join(" | "));
        }

        command
    }
}

/// The words of the shell command that `text` starts with, up to its end or its first
/// redirection. A quoted word may span lines.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.next_if_eq(&'\n').is_some() => words.extend(word.take()),
            '\'' | '"' => {
                let quoted: String = chars.by_ref().take_while(|next| *next != c).collect();
                word.get_or_insert_default().push_str(&quoted);
            }
            '\n' | '|' | ';' | '&' | '>' => break,
            c if c.is_whitespace() => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }

    words.extend(word);

    words
}

pub fn commands(workflow: &str) -> Vec<Command> {
    workflow
        .match_indices(RUN)
        .map(|(start, _)| {
            let line = workflow[..start].matches('\n').count() + 1;

            Command::parse(line, words(&workflow[start + RUN.len()..]))
        })
        .collect()
}
