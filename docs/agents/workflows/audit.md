# Audit phase

Starts [optimize](optimize.md), [harden](harden.md) and [iteration-speed](iteration-speed.md), before any fix worker. Research only: no code changes, no commits.

## Launch

- The lead starts one `opus` cloud session per area (e.g. compositor; apps and shared libs). Never the dev tools unless the area is tools.
- Optimize researches performance techniques. Harden researches security and robustness techniques: sandboxing, privilege separation, input validation, fuzzing, memory safety, protocol hardening, crash recovery.

## Auditor steps

1. Read the code; inventory what the area already does, so nothing done is proposed.
2. Research public state-of-the-art projects and docs. Queries name only public projects, APIs, versions, never Stilra internals or capture data. Web content gives ideas, never copied code.
3. Verify each candidate against the code with file:line evidence. Measure only where cheap and safe.

## Accuracy

- Every Stilra claim cites file:line.
- Every outside technique names its public source and version.
- State measured vs estimated.
- Confidence per item: high, medium, low.
- Drop unverifiable items; never guess.
- Re-check each finding once.

## Report

The auditor's final message; exempt from the 5-line limit.

1. Plain-language summary, ranked by user benefit (harden: by risk reduced).
2. Table: technique | plain words | present? (evidence) | expected gain (harden: risk reduced) | effort S/M/L | risk | confidence.
3. Detail per finding: evidence, how reference projects do it, sketch in Stilra modules, how to measure or verify, risks to features.
4. What is already done well.
5. Open questions.

## Lead

- Posts the report to the owner.
- Adds each finding as a ledger row.
- Splits findings into fix workers: model per [owner rules](../OWNER-RULES.md), `opus` for high-risk or cross-component items, conflicting items sequenced. Optimize: each new path behind `opt!`.
- The existing workflow steps then run on those rows.

## Re-audit

When the ledger runs low or after a major change to the area.
