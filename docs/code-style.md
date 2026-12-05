# Code style

Separate items, methods, and logical phases inside functions with blank lines.
Inside bodies, put a blank line before a block statement (`if`, `for`, `while`, `loop`, `match`, `let ... = match`), after its closing brace, and before a function's tail expression or final `return` when two or more statements precede it. First line of a block excepted; comments above a statement move with it. Python bodies follow the same rule for compound statements.
`scripts/checks/check-quality.py --fix <files>` inserts these blank lines (`packed-items`, `body-spacing`) in the named files; run it on your changed files before commit (`git diff --name-only main -- '*.rs' '*.py'`). Without paths it fixes the whole repo: lead only.
Write one statement per line, including the body of a Python conditional or loop.
Give parameters, fields, types, and bindings used over more than five lines descriptive names.
Reserve one-letter names for short closures, indices, and conventional coordinates or dimensions.
Aim for 80 code lines per function. Extract named steps when a function grows longer.
Name protocol and ABI values with constants, for example `KEY_ENTER` instead of `28`.
Put comments about a block above the code they explain.
Use a named struct for tuples crossing function boundaries with three fields or two fields of the same type.
Model states with an enum, for example `State::Ready` instead of `"ready"`.
Extract repeated logic into a helper on the second copy.
Prefer plain implementations to macros.
Format macro bodies like expanded Rust and document an example expansion.
Document central state structs, non-obvious fields, and invariants with `///`.
Use `#[expect(lint, reason = "...")]` for justified exceptions.
Fix quality lint failures in code. Keep existing backlog limits from growing.
