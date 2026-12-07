# Code style

Use blank lines between items, methods and logical phases.
Separate block statements except at block entry; keep leading comments attached. Separate a tail expression or final return after ≥2 statements. Apply to Python compound statements too.
Run `scripts/checks/check-quality.py --fix <changed files>` for `packed-items` and `body-spacing`. Only lead may run it without paths.
Write one statement per line, including the body of a Python conditional or loop.
Use descriptive names beyond five lines. Reserve single letters for short closures, indices, dimensions and coordinates.
Aim for ≤80 code lines per function. Extract named steps.
Name protocol and ABI constants (e.g. `KEY_ENTER`).
Put comments about a block above the code they explain.
Use named structs for cross-function tuples with three fields or two of the same type.
Model states with an enum, for example `State::Ready` instead of `"ready"`.
Extract repeated logic into a helper on the second copy.
Prefer plain implementations to macros.
Format macro bodies like expanded Rust and document an example expansion.
Document central state structs, non-obvious fields, and invariants with `///`.
Use `#[expect(lint, reason = "...")]` for justified exceptions.
Fix quality lint failures in code. Keep existing backlog limits from growing.
