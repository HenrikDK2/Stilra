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

`just run CMD` returns the exit code and saves logs in `target/run-logs/`. Pruning keeps active writers. Success normally prints one line. Failures show up to 60 lines, then `cut:` with the log path if abridged. Git queries can skip shell setup. See the [CPU cap](cpu-cap.md).

- `cargo check`/`clippy`/`build` show one line per error without source frames.
- `cargo nextest`/`test` show failures and their output.
- `git diff`/`status`/`log`/`show` print compact output.
- `cargo fmt` prints `fmt: clean` or the changed files.

## Measurement and review

- `just prune [--yes] [--hours N]` previews idle `.worktrees/` cleanup (12 h by default). Use `--yes` to apply it. Trimming skips linked build directories.
- `just measure CMD...` runs timing commands alone under `flock` on fixed cores. See [measuring](measuring.md).
- `just mutate` checks the unedited control before testing the edit. `just slowest` uses a private log directory per run. Recording replaces timings only after every selected journey completes in every pair.
- See [agent tools](agent-tools.md) for `just load`, `just profile` and `just pre-review`, and [branch ledger](branch-ledger.md) for `bin/agent branch`.

## The shell

`just run` and review recipes cache the flake environment under `target/dev-env/` via `tools/devtools/dev-env` (`GIT_TERMINAL_PROMPT=0`, no `shellHook`), keyed on the flake and `nix/`. Inside `tools/scripts/dev/dev` they keep its shell. A failed evaluation leaves `target/dev-env/failed.log`.

## Advisories

`just advisories` checks `tools/deny.toml` via `cargo-deny` ([hardening](hardening.md#advisories)). `just refresh-advisories` updates the database over SSH.
