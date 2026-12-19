# Developer tools

Harness tools live in `tools/devtools/` with entrypoints in `bin/`. Each tool supports `--help`.

```sh
bin/peek symbol Compositor::render
bin/run cargo clippy --all-targets
bin/run just check-docs
```

## peek: read

| Command | Prints |
| --- | --- |
| `bin/peek outline PATH` | items with line spans; directory shows public items |
| `bin/peek symbol NAME` | definition source (`name`, `Type::name`, or `file.rs:name`) |
| `bin/peek uses NAME` | lines naming it |
| `bin/peek find TERMS` | ranked symbols, headings, matching lines |
| `bin/peek section FILE HEADING` | one Markdown section |

Output is capped (`cut:` marks omissions).

## run: execute

`bin/run CMD` enters the flake shell, logs to `target/run-logs/`, and returns the exit code. Success prints one line; failure prints <=60 lines then `cut:` with the log path:

- `cargo check`/`clippy`/`build`: one line per error, no source frames;
- `cargo nextest`/`test`: failed tests and output;
- `git diff`/`status`/`log`/`show`: compact stat/short output;
- `grep`/`rg`: counts per file, first 20 matches;
- `cargo fmt`: `fmt: clean` or changed files.

CPU cap: [CPU cap](cpu-cap.md).

## prune, measure, kit, pre-review & branch

- `bin/prune [--yes] [--hours N]` cleans idle `.worktrees/` entries (default 12 h).
- `bin/measure CMD...` runs timing commands alone under `flock` on fixed cores ([measuring](measuring.md)).
- `bin/mutate`, `bin/load`, `bin/slowest`, `bin/profile`, `bin/pre-review`, `bin/branch`: [agent tools](agent-tools.md).

## The shell

`bin/run`, `bin/peek`, and `bin/kit` cache the flake environment under `target/dev-env/` via `tools/devtools/dev-env` (`GIT_TERMINAL_PROMPT=0`, no `shellHook`).

## Advisories

`just advisories` checks `tools/deny.toml` via `cargo-deny` ([hardening](hardening.md#advisories)).
