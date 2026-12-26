# Developer tools

Find a tool by task in the [tool index](tool-index.md). `bin/agent` delegates to the [agent harness](agent-harness.md). Stilra maintains its Rust tools under `tools/devtools/`.

```sh
bin/agent find damage_decoration packages/stilra-wm
bin/agent run --format check -- cargo clippy --all-targets
just run just check-docs
```

## Reading code

| Harness command | Output |
| --- | --- |
| `bin/agent read FILE START-END` | Inclusive range, up to 400 lines |
| `bin/agent find PATTERN [PATH...]` | Matching lines |
| `bin/agent outline FILE` | Declarations or headings with line numbers |
| `bin/agent symbol NAME . --source` | Definition source (`name` or `Type.name`) |
| `bin/agent symbol 'TERMS' . --fuzzy` | Ranked declarations |
| `bin/agent around NAME --scope .` | Definition and every line that uses it |
| `bin/agent section 'WORDS' [DIR] --preview` | Markdown sections |
| `bin/agent data FILE --sql SELECT` | Rows of a CSV, JSONL or SQLite file |

See [examples](context.md).

## Project commands

Use `just run CMD` for compact output and the command's exit code. Open the full log in `target/run-logs/`. Pruning keeps active writers. Git queries can skip shell setup. Cargo shows diagnostics and failed tests, Git summarizes queries, and rustfmt names changed files. See the [CPU cap](cpu-cap.md).

- `just prune [--yes] [--hours N]` previews idle `.worktrees/` cleanup (12 h by default). Trimming skips linked build directories.
- `just mutate` checks the unedited control before testing the edit. `just slowest` uses a private log directory per run. Recording replaces timings only after every selected journey completes in every pair.
- See [agent tools](agent-tools.md) for review and load, [measuring](measuring.md) for CPU pinning, and [branch ledger](branch-ledger.md) for `bin/agent branch`.

## The shell

`just run` and review recipes cache the flake environment under `target/dev-env/` via `tools/devtools/dev-env` (`GIT_TERMINAL_PROMPT=0`, no `shellHook`), keyed on the flake and `nix/`. Inside `tools/scripts/dev/dev` they keep its shell. A failed evaluation leaves `target/dev-env/failed.log`.

## Advisories

`just advisories` checks `tools/deny.toml` via `cargo-deny` ([hardening](hardening.md#advisories)). `just refresh-advisories` updates the database over SSH.
