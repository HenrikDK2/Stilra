//! `log-guard`: a long-lived scanner beside the test driver, spoken to over a line protocol.
//!
//! Requests on stdin: `begin <json {"name": ..., "rules": [[category, pattern, reason, level?]]}>`
//! and `stop clean|abort`; end of input also stops. Replies on stdout: `ok` or `err <message>` for
//! each request, and an unsolicited `fail <message>` once when a background scan finds a problem.

use crate::guard::{Guard, Rule, full};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;
use stilra_tool_common::Result;
use stilra_tool_common::json::Json;

const POLL: Duration = Duration::from_millis(25);

pub fn parse_rules(rules: &Json) -> Result<Vec<Rule>> {
    let mut parsed = Vec::new();

    for rule in rules.items() {
        let words: Vec<&str> = rule.items().iter().filter_map(Json::as_str).collect();
        let valid = (3..=4).contains(&words.len()) && words.len() == rule.items().len();
        crate::ensure!(
            valid && words.iter().all(|word| !word.is_empty()),
            "each expected warning needs a category, pattern and reason"
        );
        parsed.push(Rule {
            category: words[0].to_string(),
            pattern: full(words[1])?,
            level: words.get(3).unwrap_or(&"Warn").to_string(),
        });
    }

    Ok(parsed)
}

pub fn parse_daemon_warnings(text: &str) -> Result<HashMap<String, stilra_tool_common::rx::Regex>> {
    let json = Json::parse(text)?;
    let mut found = HashMap::new();

    for (name, pattern) in json.fields() {
        found.insert(
            name.clone(),
            full(
                pattern
                    .as_str()
                    .ok_or("daemon warning pattern must be text")?,
            )?,
        );
    }

    Ok(found)
}

fn request(guard: &mut Guard, line: &str) -> Result<bool> {
    if let Some(body) = line.strip_prefix("begin ") {
        let json = Json::parse(body)?;
        let rules = parse_rules(json.get("rules"))?;
        guard.begin(json.get("name").as_str().unwrap_or_default(), rules)?;

        return Ok(false);
    }

    match line {
        "stop clean" => {
            guard.finish()?;
            guard.record_time();
            Ok(true)
        }
        "stop abort" => Ok(true),
        other => Err(format!("unknown request {other:?}")),
    }
}

fn reply(out: &mut impl Write, text: &str) {
    let _ = writeln!(out, "{}", text.replace('\n', "\\n"));
    let _ = out.flush();
}

pub fn run(
    directories: Vec<PathBuf>,
    daemon_warnings: HashMap<String, stilra_tool_common::rx::Regex>,
) -> Result<()> {
    let mut guard = Guard::new(directories, daemon_warnings)?;
    let (sender, lines) = mpsc::channel();

    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            if sender.send(line).is_err() {
                return;
            }
        }
    });

    let mut out = std::io::stdout();
    let mut failed = false;

    loop {
        match lines.recv_timeout(POLL) {
            Ok(Err(error)) => return Err(format!("log-guard input: {error}")),
            Ok(Ok(line)) => match request(&mut guard, &line) {
                Ok(stop) => {
                    reply(&mut out, "ok");

                    if stop {
                        return Ok(());
                    }
                }
                Err(message) => reply(&mut out, &format!("err {message}")),
            },
            Err(mpsc::RecvTimeoutError::Timeout) if !failed => {
                if let Err(message) = guard.scan() {
                    failed = true;
                    reply(&mut out, &format!("fail {message}"));
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return guard.finish(),
        }
    }
}
