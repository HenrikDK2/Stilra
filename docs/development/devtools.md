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

`just run CMD` logs to `target/run-logs/` and returns the exit code. Git queries can skip shell setup. Success prints one line; failure prints <=60 lines then `cut:` with the log path:

- `cargo check`/`clippy`/`build`: one line per error, no source frames;
- `cargo nextest`/`test`: failed tests and output;
- `git diff`/`status`/`log`/`show`: compact stat/short output;
- `cargo fmt`: `fmt: clean` or changed files.

CPU cap: [CPU cap](cpu-cap.md).

## Measurement and review

- `just prune [--yes] [--hours N]` cleans idle `.worktrees/` entries (default 12 h).
- `just measure CMD...` runs timing commands alone under `flock` on fixed cores ([measuring](measuring.md)).
- `just mutate`, `just load`, `just slowest`, `just profile`, `just pre-review`: [agent tools](agent-tools.md). `bin/agent branch`: [branch ledger](branch-ledger.md).

## The shell

`just run` and review recipes cache the flake environment under `target/dev-env/` via `tools/devtools/dev-env` (`GIT_TERMINAL_PROMPT=0`, no `shellHook`), keyed on the flake and `nix/`. Inside `tools/scripts/dev/dev` they keep its shell. A failed evaluation leaves `target/dev-env/failed.log`.

## Advisories

`just advisories` checks `tools/deny.toml` via `cargo-deny` ([hardening](hardening.md#advisories)). `just refresh-advisories` updates the database over SSH.
