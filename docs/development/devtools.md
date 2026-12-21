# Developer tools

Find a tool by task in the [tool index](tool-index.md). `bin/agent` and `bin/branch` delegate to the [agent harness](agent-harness.md). Stilra maintains its Rust tools under `tools/devtools/`.

```sh
bin/agent find damage_decoration packages/stilra-wm
bin/run cargo clippy --all-targets
bin/run just check-docs
```

## Reading code

| Harness command | Output |
| --- | --- |
| `bin/agent read FILE START-END` | Inclusive range, up to 400 lines |
| `bin/agent find PATTERN [PATH...]` | Matching lines |
| `bin/agent outline FILE` | Declarations or headings with line numbers |

For Rust queries, run `tools/devtools/dev-env peek` with one of these argument lists. It builds the local tool when needed. See [examples](context.md).

| Arguments | Output |
| --- | --- |
| `outline PATH` | Items with line spans, public items for directories |
| `symbol NAME` | Definition source (`name`, `Type::name`, or `file.rs:name`) |
| `uses NAME` | Lines naming it |
| `find TERMS` | Ranked symbols, headings and matching lines |
| `section FILE HEADING` | One Markdown section |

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

`bin/run` and `bin/kit` cache the flake environment under `target/dev-env/` via `tools/devtools/dev-env` (`GIT_TERMINAL_PROMPT=0`, no `shellHook`), keyed on the flake and `nix/`. Inside `tools/scripts/dev/dev` they keep its shell. A failed evaluation leaves `target/dev-env/failed.log`.

## Advisories

`just advisories` checks `tools/deny.toml` via `cargo-deny` ([hardening](hardening.md#advisories)).
