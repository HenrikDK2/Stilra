# Hardening checks

Detection tools for security and bug fixes. Tools run on the pinned toolchain through `tools/scripts/dev/dev`; none downloads another toolchain.

## Fuzzing

`just fuzz` lists targets, `just fuzz NAME [--time SECS]` runs one (default 60 s), `just fuzz all` each in turn. Targets are cargo-fuzz crates beside the code, in `<crate>/fuzz/fuzz_targets/`:

| Target | Covers |
| --- | --- |
| `dbus_message` | D-Bus wire messages (`stilra-dbus`) |
| `pipewire_frame` | PipeWire frames (`stilra-pipewire`) |
| `wm_config` | compositor config (`wm-core`) |
| `config_theme` | theme and look files (`stilra-config`) |
| `image_decode` | image and SVG thumbnails (`stilra-image`) |
| `desktop_metadata` | desktop entries, INI, MIME globs (`stilra-desktop`) |

Corpora and crashes stay in `.target/harden/fuzz/NAME/`; any file in `crashes/` fails the run. The first line names the sanitizer; without an ASan runtime, debug assertions and overflow checks catch panics. Install `cargo-fuzz` with `cargo install cargo-fuzz --locked`; without it the exit code is 3. Keep the empty `[workspace]` table in new fuzz crates.

## Sanitizers

`just sanitize CRATE` runs ASan tests when the sysroot has the runtime, else Miri on modules containing `unsafe`. The first line reports the mode; exit 3 means neither exists.

## Advisories

`just advisories` runs cargo-deny (advisories, licenses, bans) from [`deny.toml`](../../tools/deny.toml); it exits nonzero for any unignored finding. Report findings; ignoring one needs owner approval. Without network, pass `--db DIR` or set `STILRA_ADVISORY_DB` to an advisory-db snapshot. `--json OUT` keeps diagnostics for the ledger.

## Ledger

`just harden-ledger OUT.md [INPUT...]` merges crash directories, sanitizer or Miri logs (deduplicated by top stack frames), cargo-deny JSON, nextest JUnit or CI logs (failing, flaky and ignored tests) and audit files (`id | class | severity | file | cause`) into `id | class sec/bug | severity | source | file | evidence cloud/owner | status`. An existing OUT.md keeps its statuses and owner evidence.

## CI

[Harden](../../.github/workflows/harden.yml) runs on `staging` pushes beside the other workflows: advisories, then each target for 20 s, within a 10-minute limit.
