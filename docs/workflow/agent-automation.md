# Protected acceptance automation — lead/CI setup only

Setup/failure diagnosis only. Canonical [plan](agent-assignment.md#plan-before-editing), [acceptance](verification.md#independent-acceptance).

## Wire once into existing lifecycle

1. **Dispatch:** lead approves the compact assignment and exports a policy JSON (example: `integration/agent-policy.example.json`) into a protected store. Run `nix develop -c python3 <trusted-copy>/agent-verify.py plan <policy.json>` before permitting implementation. Pin base, ownership, acceptance, contracts, regression/harness paths and exact commands. Resolve open risks; review quality, not just schema validity. Use one task per launcher session; select model through launcher settings, not prompts.
2. **Handoff:** worker submits base, test-only red SHA (when required), candidate SHA and existing evidence. Retain normal `just handoff-ready`/`just handoff-review` workflow. Lead/CI allocates two clean private checkouts for red/green (green only for non-behavior tasks). Start a fresh read-only reviewer at the candidate, with assignment, canonical contracts and diff, not implementer conversation/claims. Require all acceptance findings resolved; export a reviewer record from the trusted launcher (example: `integration/agent-review.example.json`).
3. **Acceptance:** run the protected verifier automatically at the handoff/merge boundary, from a trusted environment. Example below uses absolute private paths and the existing Nix environment; policy commands must invoke the approved isolated test mechanisms. Do not copy the candidate's version of the verifier into the trusted runner.

```sh
nix develop -c python3 /protected/agent-verify.py verify /protected/task.json \
  --review /protected/review.json --green /private/green --candidate "$CANDIDATE_SHA" \
  --red /private/red --red-sha "$RED_SHA" --output /protected/evidence/new-run
```

Approved docs or maintenance work: omit `--red`/`--red-sha`; give `no_regression_reason`. All behavior changes require red with identical regression command at both revisions. Add tests only in approved paths; freeze relevant harness, existing tests, gate/config paths and workflows during implementation. Changes require lead-approved policy/baseline and fresh verification. Red must emit the exact stable intended assertion from trusted harness, not setup/compile errors or generic `FAILED`. Run assigned `just break-check`.

4. **Integration:** allow `just handoff-verified`/merge only when the protected process returns zero and its new `result.json` says pass for the exact task, policy and candidate. Keep combined-tip verification and owner approvals; if candidate or policy changes, rerun. Store logs/evidence using existing assignment references. Start fresh sessions for rework or next task; use existing session review to improve rules. Never remove approvals, isolation, live-test or push restrictions to automate.

## What the verifier checks

- Plan fields, no unresolved risks, explicit task type, full SHA and approved argv/timeouts; protected scope and frozen paths.
- Clean exact checkouts, base ancestry and in-scope diff; distinct review session record pinned to task, policy hash and candidate, all acceptance covered, no unresolved findings.
- A test-only commit directly after base, ancestral to candidate; no changes to approved tests/harness after red. Independently executes the same regression command expecting the specific failing line and exit at red, then success without that line at green; runs assigned acceptance gates at green.
- Returns nonzero on any failure; logs to a new evidence directory, records command, revision, exit and log hash. Does not merge, push, reset, change test files, create worktrees, start agents or alter runner permissions.

## Trust boundary and limitations

The gate is neither sandbox nor launcher. Lead/CI/orchestrator protects policy, verifier, reviewer identity, evidence and integration permission from worker writes. Run candidates in disposable isolation (existing private sandbox + OS/CI boundary); deny access to other checkout, trusted files, credentials, protected Git metadata and unrelated processes. Protect runner commands, harness and dependencies. Separate chats are not independent if they share writable files or communicate. The verifier checks recorded session ID; trusted launcher attests actual independence/provenance. Exit status cannot prove test adequacy or semantics. Review scope, reuse, coverage and test integrity; retain owner approvals.

Lifecycle hooks/model selection require a repository adapter. Until real handoff/integration rejects missing, stale or failed protected evidence, use lead-mediated independent acceptance; do not claim automation is enforced. Validate per `README-MIGRATION.md`.
