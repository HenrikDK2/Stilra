//! `token-ledger`: content-free per-call ledger of agent sessions (Claude Code transcripts, Codex
//! rollouts) with audit, replay and guards.

use super::args::Args;
use super::ledger_audit::audit;
use super::ledger_guard::{guards, validate};
use super::ledger_load::{header, load_all};
use super::ledger_replay::replay;
use super::ledger_source::dead_context;
use super::ledger_summary::summary;
use super::ledger_walk::walk;
use crate::common::Result;
use std::io::Write as _;
use std::process::ExitCode;

const HELP: &str = "\
Content-free per-call ledger of agent sessions (Claude Code transcripts, Codex rollouts).

    scripts/dev/token-ledger ledger FILE...      one TSV row per event (no transcript text)
    scripts/dev/token-ledger summary FILE...     per-session metrics and cache breaks
    scripts/dev/token-ledger audit FILE...       ranked amplification sources
    scripts/dev/token-ledger replay FILE... --lever SPEC   counterfactual cost of a lever
    scripts/dev/token-ledger validate FILE...    check the replay assumptions on the ledger
    scripts/dev/token-ledger guards FILE...      information-loss signals

FILE is a Claude Code transcript (`~/.claude/projects/<slug>/<id>.jsonl`), a Codex rollout
(`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`), a ledger TSV written by `ledger`, or the
legacy lead ledger (`.agents/p2-data/lead-calls.tsv`: one `call` row per content block, usage on
the first block only). Rows carry sizes, token counts, tool names, a command class and a short
hash of the read path or command, never text.

Options (summary, audit, replay, validate, guards): --raw keeps rows copied between sessions;
--top N rows of the audit table (15); --lever SPEC replay lever, repeatable:
  shrink:SOURCE=BYTES  drop-calls:TOOL  batch-notify:SECONDS  prefix:-TOKENS|-N%
  trim-turns:TRIGGER=N  rotate:LIMIT=FLOOR  nobreak:CAUSE
";

fn run_command(command: &str, rest: &[String]) -> Result<Vec<String>> {
    if command == "ledger" {
        let mut lines = vec![header()];
        lines.extend(
            load_all(rest, false)?
                .iter()
                .map(super::ledger_row::Row::tsv),
        );

        return Ok(lines);
    }

    if !["summary", "audit", "replay", "guards", "validate"].contains(&command) {
        return Err(format!("unknown command {command:?}; see --help"));
    }

    let parsed = Args::parse(rest, &["--top", "--lever"], &["--raw"])?;

    if parsed.positional.is_empty() {
        return Err("the following arguments are required: files".into());
    }

    let sessions = walk(&load_all(&parsed.positional, parsed.flag("--raw"))?);

    match command {
        "summary" => Ok(summary(&sessions)),
        "audit" => {
            let mut lines = audit(&sessions, parsed.number("--top", 15)?)?;
            let shares: Vec<String> = dead_context(&sessions, &[10, 50, 200])
                .iter()
                .map(|(age, share)| format!(">{age}: {:.0}%", share * 100.0))
                .collect();
            lines.push(format!(
                "dead context (share of carried event tokens re-read > N calls after \
                 insertion): {}",
                shares.join(", ")
            ));

            Ok(lines)
        }
        "replay" => {
            let specs: Vec<String> = parsed
                .values("--lever")
                .iter()
                .map(ToString::to_string)
                .collect();
            let (before, after, calls, kept) = replay(&sessions, &specs)?;

            Ok(vec![format!(
                "${before:.2} -> ${after:.2} ({:+.1}%), calls {calls} -> {kept}",
                (after / before - 1.0) * 100.0
            )])
        }
        "guards" => Ok(guards(&sessions)),
        _ => Ok(validate(&sessions)),
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let Some((command, rest)) = args.split_first() else {
        print!("{HELP}");

        return ExitCode::SUCCESS;
    };

    if ["-h", "--help"].contains(&command.as_str()) {
        print!("{HELP}");

        return ExitCode::SUCCESS;
    }

    match run_command(command, rest) {
        Ok(lines) => {
            let mut out = std::io::BufWriter::new(std::io::stdout().lock());

            for line in lines {
                if writeln!(out, "{line}").is_err() {
                    break;
                }
            }

            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("token-ledger: error: {message}");

            ExitCode::from(2)
        }
    }
}
