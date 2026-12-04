# Code quality audit: compression and readability

No files were edited. Clippy counts come from `nix develop -c cargo clippy --workspace --all-targets -- -W ...`. Threshold tests used `CLIPPY_CONF_DIR=/tmp/ccX` (a temp `clippy.toml`). File metrics come from the throwaway script `/tmp/qtool/m.py` (248 tracked .rs/.py files).

## 1. Pattern summary (147 verified findings)

| pattern | n | | pattern | n |
|---|---|---|---|---|
| magic-numbers | 35 | | crammed-statements | 6 |
| giant-function | 26 | | stringly-typed | 6 |
| duplicated-code | 17 | | removed-blank-lines | 5 |
| dense-one-liner | 11 | | unclear-control-flow | 5 |
| missing-comments | 10 | | macro-abuse | 3 |
| tuple-soup | 8 | | deep-nesting / formatter-defeated | 2 / 2 |
| cryptic-names | 7 | | mixed-concerns, implicit-state, misleading-names, suppressed-lint | 1 each |

- 29 of 147 (about 20%) are flagged as compression to fit. They cluster in files at 285-300 lines: 18 files are at 285 lines or more, 40 are at 250-300.
- History scan: no commit removed 10 or more blank lines. Blank lines were never written in the first place rather than stripped later. The terse, token-saving culture produces dense code from the start, and the 300-line cap rewards it.
- The repo as a whole is blank-starved: the median file is 1.5% blank lines. Of the 100 files over 150 lines, 64 have under 2% blank lines. 136 files have at least one place where an item follows the previous one with no blank line.
- Worst examples:
  - `crates/wm/compositor/src/handlers/mod.rs:29,57`: the `requests!` macro is written without spaces (about 140 chars per line). The `add!(...)` call is about 350 chars on one line.
  - `crates/wm/compositor/src/main.rs:29`: `main` runs 270 lines in a file of 298 of 300. Poll tokens are bare `10 =>`, `9 => break`, `8 =>`.
  - `crates/wm/core/src/config/parser/blocks.rs:44`: `finish()` is about 150 lines. The file is exactly 300 lines with 0 blank lines.
  - `crates/wm/compositor/src/state/commit.rs:4`: `commit_now` is 226 lines, nested about 8 deep, with early returns that are easy to miss.
  - `crates/wm/compositor/tests/support/client_events.rs:64`: the `events!` macro is 215 chars on one line.
  - `crates/wm/compositor/src/backend/kms/dispatch.rs:100`: `held(29, 97) && held(56, 100)` and `code == 14` encode the emergency-exit chord with raw evdev codes.
  - `crates/wm/compositor/src/render/hdr_surface.rs:218`: the HDR path state machine is `&'static str`, compared against literals in 10 places.
  - `scripts/config_flow.py:86`: one 237-char line holds flags, env and a 7-line config written with `\n` escapes.
  - `crates/wm/sys/src/memory.rs:47`: seal masks `15`, `0x17`, `0x07` and `fcntl(...,1033,...)` are bare numbers at a security boundary.

## 2. AGENTS.md rule changes

The rule from commit 917f2f9 ("Never compress to fit...") is already on `main`, but nothing enforces it. The current Talk/Tokens text feeds dense code: "terse" and "short words" read as guidance for code too. Suggested lines, written in the file's terse style:

- `Talk` and `Tokens` rules cover prose and token use only. Code follows `docs/code-style.md`, never caveman style.
- New `docs/code-style.md` (one fact per line):
  - Blank line between items, impl methods, and logical phases inside a fn.
  - One statement per line. No `if ...: body` on one line in Python.
  - Names: descriptive for fn params, struct fields, types, and bindings that live past about 5 lines. One letter only for closures, loop indices, and x/y/w/h geometry.
  - Fn body about 80 code lines at most. Over that: extract named steps.
  - No bare protocol/ABI numbers: name a `const` (evdev, X11, DRM, ioctl, signal, poll token, layer). No meaningful trailing comment on a closing brace.
  - Tuples with 3 or more fields, or 2 or more fields of the same type, cross fns only as named structs. No `&'static str` state machines: use an enum.
  - Repeated logic: write a helper on the second copy (Rect ops, lock, wait loops).
  - `macro_rules!` bodies formatted by hand like rustfmt output, with a doc comment showing the expansion. Plain impls are preferred.
  - `///` doc on every central state struct and every non-obvious field or invariant.
  - `#[allow]` forbidden. Use `#[expect(lint, reason = "...")]`.
- Edit the Rules bullet to: "File limit counts code lines (not blank, not comment). Over the limit: split by concern."
- Add: "`just lint` runs `scripts/check-quality.py`. A failure means fixing the code, not adding exemptions."

## 3. Mechanical enforcement

### Clippy: `[workspace.lints.clippy]` plus a new `clippy.toml`

Counts are violations today.

| lint | config | count | verdict |
|---|---|---|---|
| too_many_lines | threshold 100 / 80 / 60 | 29 / 47 / 74 | enable at 100 now, lower to 80 after the backlog. It counts code lines only, so blank lines never trip it. |
| cognitive_complexity | 30 / 25 (default) / 20 / 15 | 5 / 8 / 15 / 23 | enable at 25 |
| excessive_nesting | 6 / 5 / 4 | 48 / 122 / 313 (counted per block) | enable at 6 |
| many_single_char_names | default 4 | 53 | enable |
| similar_names | - | 9 | enable |
| too_many_arguments | threshold 6 (default 7 is on today) | 14 | set 6 |
| struct_excessive_bools | - | 5 | enable |
| items_after_statements | - | 7 | enable |
| undocumented_unsafe_blocks | - | 1 | deny (backs an existing AGENTS rule) |
| allow_attributes, allow_attributes_without_reason | - | 4 existing `#[allow]` | deny |
| doc_markdown | - | 70 | skip (noise) |
| min_ident_chars | default allowlist | 1841 (s 294, p 181, r 179, b 161...) | skip: closures dominate. A custom check covers params and fields instead. |
| missing_docs_in_private_items | - | 1923 | skip: too noisy |

`type_complexity` is already on through `clippy::all` and has 0 violations.

### New `scripts/check-quality.py` (run in `just lint` after `check-lines.py`)

Checks marked "fail" break the build. Each has a `--fix` where the fix is mechanical.

1. **packed-items** (fail). In Rust: a line that is `}` or `};` at column 0, followed by an item start (`fn`, `struct`, `impl`, `#[`, ...). Also an impl-level `    }` followed by `    fn`. In Python: `def`/`class` preceded by a non-blank line that is not a decorator. Today: 136 files trip; 90 have 3 or more, 64 have 5 or more. Worst: x11/requests.rs 32, core/focus.rs 24, sys/event.rs 20, x11/lib.rs 17. `--fix` inserts the blank lines. Only 5 files would go over 300 physical lines afterwards, and none if rule 4 lands.
2. **long-line** (fail). Lines over 100 chars in .rs are lines rustfmt gave up on (macro bodies, giant string literals). Python uses the same limit. Today: 55 lines in 29 .rs files (worst: vk/ffi/functions.rs 12) and 62 lines in 18 .py files. Allow raw-string data lines only through a named exempt list.
3. **python-format** (fail). Add `ruff` to the flake devShell; it is a dev tool, not a crate dependency. Run `ruff format --check scripts crates/wm/bench/src`. Rough proxy measured today: 549 commas without a following space in 10 files (pointer_flows 159, effects_flow 122, protocol_flow 64). Run one reformat commit first.
4. **multi-statement** (fail). Rust: 2 or more `;` on a line outside strings, `for`, and `[T; N]`. Python: `;` or `if/for/with ...: body` on one line. Today: 4 .rs and 3 .py files.
5. **single-letter API names** (ratchet). Single-letter fn params or struct fields other than `x/y/z/w/h/i/j/n/_`. Today (rough regex): 318 params in 83 files, 186 field-like lines. Store per-file counts in `scripts/quality-baseline` and fail if any count rises.
6. **unformatted macro_rules** (fail). A `macro_rules!` body on one line, or `=>{` with no space. Hits: handlers/mod.rs, nested.rs, client_events.rs, vk/ffi/functions.rs.
7. Density, meaning average non-whitespace chars per line above 1.5 times the repo median (22.1): 16 files, mostly legitimate font and FFI tables. Report only, never gate.
8. Blank-ratio floor: rejected. The median is 1.5%, so a floor fails everything and adds nothing over packed-items.
9. Shrink-only commit detection: rejected. The history has no blank-strip commits, so there is no signal.

## 4. The 300-line rule

Keep 300, but change `scripts/check-lines.py` to count code lines only: not blank, not `//` or `#` comment, not doc comments. Blank lines and comments then never push a file toward the limit, so stripping them gains nothing.

- Today 15 files have 285 or more code lines and 30 have more than 250, so the change frees room without raising the cap.
- Raising the cap was rejected. The cap is not the cause; the incentive to strip whitespace and comments is.
- Change the error text to "split by concern; never compact".
- Packed-items (3.1) plus too_many_lines (3, at 100) close the other direction: compressing a file to fit is blocked mechanically.

## 5. Refactor backlog

Start these after the tooling lands, in this order: blank-line `--fix` commit, ruff reformat, then the items below. Groups follow module ownership.

- **compositor/render + effects**: render.rs `compose_scene` and its `&&/||` paint expression; hdr_surface.rs (`HdrPath` enum, `plan`, `Image` docs); effects/cache.rs `tile`; blur.rs `Grid::tile`; a shared theme consts module. Add `Rect::subtract`, `Rect::union` and `State::scene()` in wm_core.
- **compositor/state + handlers**: commit.rs `commit_now`; a `Configure` struct (replaces the 4-tuple); lifecycle reset methods; `Surface` field groups and docs; handlers/mod.rs macros (`requests!`, `add!`); shell.rs positioner enums and anchor bitflags; shm.rs `copy_damage` docs and a format table; lock and focused-client helpers.
- **compositor/main + backend + input**: main.rs split into setup helpers and `run_loop`; a shared `token` module; kms/dispatch.rs split, using evdev consts from wm_sys; nested.rs `events!` macro; kms.rs `PlanProperty` struct; input.rs `MODIFIER_KEYS` table and `Modifiers` struct; move `release_reloaded_focus` out of config.rs; xwayland/manager.rs `dispatch`; overlay.rs consts.
- **compositor tests**: client.rs `main` into a Mode enum; `ChildSurface` struct; client_events.rs macro; xwayland.rs `private()`; a `wait_for` helper; X11 test consts.
- **core**: config/parser.rs into a Parser struct; blocks.rs `finish` and keybinds, with a `BlockKind` enum; focus.rs docs, a `WORKSPACES` const and blank lines; a `CTRL` const; layout `MIN_TILE`/`BORDER`.
- **display + color**: displayid.rs, cta.rs and metadata.rs named tags and offsets; lib.rs `parse` split; rows.rs explicit format enum and `HdrTables` struct (shared with sys `color_hdr::Tables`).
- **sys**: named ioctl, fcntl, mman and signal consts (memory.rs, vt.rs, event.rs, drm); color_hdr.rs docs, stage helpers and table struct; opacity.rs `eight` renamed to `blend_avx2`, with helpers hoisted; vk/instance.rs `pick`; a shared private syscall module; event.rs move from `#[path]` to a directory.
- **x11**: decode.rs misleading `event`/`window` bindings; opcode, CW and atom consts (requests.rs, wm.rs, lib.rs); lib.rs setup parser names; split wm.rs into atoms, ewmh and metadata.
- **bench**: main.rs `USAGE` const (the current usage text is stale); surface.rs Mode enum; driver.py, bench_session.py, desktop.py and bench_xwayland.py cleanup.
- **shared/image**: jpeg.rs names (Z, R, h, mx, ...) plus marker consts and DQT/DHT methods; scan.rs (`AcScan` struct replaces the allow); inflate.rs `decode` split; png.rs `Pass` struct and `ColorType` enum; scale.rs `render` split.
- **wallpaper + calibrate**: screen.rs `paint` split and a `Damage` type; main.rs scheduling helpers and token consts; options.rs docs; calibrate pattern.rs `Step` enum and key consts.
- **scripts**: protocol_flow.py `inject`; config_flow.py, wallpaper_flow.py and timing_flows.py one-liners; output_color_flow.py case table and `pq_to_nits`; effects_reference.py `Scene` dataclass.

