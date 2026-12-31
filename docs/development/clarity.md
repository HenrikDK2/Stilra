# Readability of new code

`just tool check-quality` runs in lint and prepush. Naming baselines stay in
force across the whole tree. Additional Rust checks apply to new lines,
including untracked files. They report the location and a suggested repair
and never rewrite code.

The comparison uses the merge base with origin/dev, falling back to main.
At the base itself, it checks working edits or the tip commit on a clean
tree. Moves, whitespace-only edits, incoming merge lines and generated files
are excluded locally. Fast CI sets `STILRA_CHECK_BASE` to check the full pushed
range, including merges. New branches and manual runs compare with
origin/main. Staging checks the merge base with origin/main to include all
unpromoted changes.

- Name modules for their job. Reserve generic names like `common` for tests.
- Separate a multiline control block from the next step with a blank line.
  Short consecutive guards and a final one-line result can stay together.
- Break up runs longer than twelve statements with a comment or a blank
  line. Repetitive lists and runs with fewer than half their lines new are exempt.
- Keep a chain of method calls together instead of binding the same variable
  three times. Borrowed intermediate values can need a name.
- Avoid immediately unpacking multiline tuples of three or more values.
  Use named fields for repeated types in triples and longer tuples. A
  destructured parameter still counts toward the six argument limit.
  Pass the existing [Files view](../../packages/stilra-files/view/src/viewport.rs)
  when painting a grid. For cache keys, name each input as in
  [GridKernel](../../libs/platform/sys-vulkan-resources/src/blur_kernel.rs).
- Block on readiness instead of spinning.
- Share repeated work in product code. Ten matching lines with at least six
  statements or block openings and five newly written lines merit review.

The checker reads source tokens. It does not expand macros, resolve type
aliases or infer whether similarly shaped code serves the same purpose.
Use [coding style](coding-style.md) during review.
