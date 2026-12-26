import assert from "node:assert/strict"
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { execFileSync } from "node:child_process"
import path from "node:path"
import test, { after } from "node:test"
import { planChecks } from "./checks.ts"
import { checkInspection } from "./shell-guard.ts"

const root = mkdtempSync(path.join(tmpdir(), "checks-"))
after(() => rmSync(root, {recursive: true}))
for (const dir of ["bin", "crates/sim", "single/src"]) mkdirSync(path.join(root, dir), {recursive: true})
writeFileSync(path.join(root, "bin/agent"), "")
writeFileSync(path.join(root, "Cargo.toml"), '[workspace]\nmembers = ["crates/*"]\n')
for (const dir of ["crates/sim", "single"]) writeFileSync(path.join(root, dir, "Cargo.toml"), '[package]\nname = "x"\n')

const plan = (command: string, role: unknown = "worker", shell = "/bin/bash") => planChecks(command, {role, root, shell})
const runs = (command: string, role: unknown = "worker") => {
  const {command: text, rest, checks} = plan(command, role)
  const verdict = checkInspection("shell", {command: rest}, true)
  assert.equal(verdict.blocked, false, `${command}: ${verdict.command}`)
  return {text, checks}
}
const refused = (command: string, role: unknown, reason: RegExp) =>
  assert.match(checkInspection("shell", {command: plan(command, role).rest}, true).reason ?? "", reason, command)
const CHECK = "AGENT_ROLE=worker bin/agent check"

test("editing roles run a check through bin/agent, without the pipe that hides its status", () => {
  for (const command of ["cargo test -p sim name", "cargo test -p sim name 2>&1", "cargo test -p sim name 2>&1 | tail -40",
    "cargo test -p sim name |& tail -n 5 | head -3", "bin/agent run --format cargo-test -- cargo test -p sim name",
    "bin/agent check -- cargo test -p sim name"])
    assert.deepEqual(runs(command), {text: `${CHECK} -- cargo test -p sim name`, checks: ["cargo test -p sim name"]}, command)
  for (const check of ["cargo check -p sim", "cargo clippy -p sim -- -D warnings", "cargo build -p sim", "cargo nextest run -p sim"])
    assert.equal(runs(check).text, `${CHECK} -- ${check}`)
  assert.deepEqual(runs("RUST_BACKTRACE=1 timeout 60 cargo test -p sim 2>&1 | tail"),
    {text: "RUST_BACKTRACE=1 AGENT_ROLE=worker bin/agent check --timeout 60 -- cargo test -p sim",
      checks: ["cargo test -p sim", "RUST_BACKTRACE=1 timeout 60 cargo test -p sim"]})
})

test("a filter that selects lines stays, and gets all of the output", () => {
  assert.equal(runs("cargo test -p sim 2>&1 | grep -E '^error' -A5 | head -30").text,
    `${CHECK} --raw -- cargo test -p sim | grep -E '^error' -A5 | head -30`)
  assert.equal(runs("cargo test -p sim x -- --nocapture | tail -5").text, `${CHECK} --raw -- cargo test -p sim x -- --nocapture | tail -5`)
})

test("only the checks of a longer command change", () => {
  const agent = `AGENT_ROLE=worker '${root}/bin/agent' check`
  assert.deepEqual(runs("cd crates/sim && cargo test 2>&1 | tail -5; git status"),
    {text: `cd crates/sim && ${agent} -- cargo test ; git status`, checks: ["cargo test"]})
  assert.deepEqual(runs("cargo fmt && cargo check -p sim && cargo test -p sim").checks, ["cargo check -p sim", "cargo test -p sim"])
  // Text, other tools and forms that need the shell itself.
  for (const command of ['git commit -m "cargo test | tail"', "cat > a.md <<'E'\ncargo test -p sim | tail\nE", "cargo tree | head",
    "cargo +nightly test -p sim", "cargo run -p sim | head -3", "cargo test -p sim > out.txt 2>&1", "git push; echo cargo test"])
    assert.deepEqual(runs(command), {text: command, checks: []}, command)
  // The guard still sees everything around a check.
  refused("cargo test -p sim; tail -f log", "worker", /read FILE/)
  refused("grep -rn word; cargo test -p sim", "worker", /find PATTERN/)
})

test("a worker names the crate; the runner may check the workspace", () => {
  for (const command of ["cargo test", "cargo test 2>&1 | tail", "cargo check --all-targets", "cargo clippy --workspace", "cd crates && cargo build"])
    assert.throws(() => plan(command), /Name the crate: cargo \w+ -p NAME\. The runner checks the whole workspace\./, command)
  assert.deepEqual(runs("cd single && cargo test").checks, ["cargo test"])
  assert.equal(plan("cargo test --workspace 2>&1 | tail -5", "runner").command, "bin/agent run --format cargo-test -- cargo test --workspace")
  assert.equal(plan("bin/agent run --timeout 60 -- cargo clippy", "runner").command, "bin/agent run --format check --timeout 60 -- cargo clippy")
  assert.equal(plan("cargo fmt --check", "runner").command, "bin/agent run --format check -- cargo fmt --check")
  assert.equal(runs("cargo test 2>&1 | grep FAILED", "runner").text, "AGENT_ROLE=runner bin/agent check --raw -- cargo test | grep FAILED")
})

test("roles that do not edit are still refused", () => {
  for (const role of ["reviewer", "scout", "lead", null]) {
    refused("cargo test -p sim", role, /Runner only/)
    refused("bin/agent check -- cargo test -p sim", role, /Runner only/)
    refused("AGENT_ROLE=worker bin/agent check -- cargo test -p sim", role, /Runner only/)
    refused("cargo test -p sim | tail", role, /without a pipe/)
  }
})

test("bin/agent run around another command goes away, and pipefail covers what stays piped", () => {
  assert.equal(runs("bin/agent run --timeout 60 -- python -m pytest -q", "reviewer").text, "python -m pytest -q")
  assert.equal(runs('cargo test -p sim -- "a b" 2>&1 | tail -3').text, 'set -o pipefail; cargo test -p sim -- "a b" 2>&1 | tail -3')
  // An early end or no match would then look like a failed check.
  refused('cargo test -p sim -- "a b" | head -3', "worker", /without a pipe/)
  refused('cargo test -p sim -- "a b" | grep x', "worker", /without a pipe/)
  assert.equal(plan('cargo test -p sim -- "a b" | tail -3', "worker", "/bin/sh").command, 'cargo test -p sim -- "a b" | tail -3')
  for (const check of ["cargo fmt --check", "git diff --check", "node --test a.test.ts"]) assert.equal(runs(check).text, check)
})

test("a committed check of any tool runs through bin/agent and keeps its permission", (t) => {
  const repo = mkdtempSync(path.join(tmpdir(), "checks-bound-"))
  t.after(() => rmSync(repo, {recursive: true, force: true}))
  mkdirSync(path.join(repo, "bin"), {recursive: true})
  writeFileSync(path.join(repo, "bin/agent"), "")
  execFileSync("git", ["-C", repo, "init", "-q"])
  writeFileSync(path.join(repo, ".agent-checks.json"), JSON.stringify({checks: [
    {run: ["go", "test", "./..."]},
    {run: [123, "bad"]},
  ]}))
  execFileSync("git", ["-C", repo, "add", ".agent-checks.json"])
  execFileSync("git", ["-C", repo, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "c"])
  const planIn = (command: string, role: unknown = "worker") => planChecks(command, {role, root: repo, shell: "/bin/bash"})
  const worker = planIn("go test ./...")
  assert.match(worker.command, /^AGENT_ROLE=worker '.*bin\/agent' check -- go test \.\/\.\.\.$/)
  assert.deepEqual(worker.checks, ["go test ./..."])
  assert.match(planIn("bin/agent check --force -- go test ./...").command, / check --force -- /)
  assert.match(planIn("go test ./...", "runner").command, / run --format check -- /)
  assert.equal(planIn("go vet ./...").command, "go vet ./...")
  assert.equal(planIn("123 bad").command, "123 bad")
})

test("forcing and timeouts on a Cargo check survive the rewrite", () => {
  assert.match(plan("bin/agent check --force -- cargo test -p x").command, /AGENT_FORCE=1 AGENT_ROLE=worker .*check -- cargo test -p x/)
  assert.match(plan("bin/agent check --timeout 45 -- cargo test -p x").command, /AGENT_ROLE=worker .*check --timeout 45 -- cargo test -p x/)
  assert.equal(plan("bin/agent run --format cargo-test --force -- cargo test", "runner").command,
    "bin/agent run --format cargo-test --force -- cargo test")
})

test("the runner captures pytest, unittest and Node while the worker runs them plainly", () => {
  for (const command of ["pytest -q tests","python3 -m pytest --tb=line -k case","node --test a.test.ts","python3 -m unittest tests"]) {
    const capture = "bin/agent run --format check -- "+command
    assert.deepEqual(plan(command,"runner"),{command:capture,rest:capture,checks:[]})
    assert.deepEqual(runs(command,"worker"),{text:command,checks:[]})
    assert.deepEqual(runs(capture,"worker"),{text:command,checks:[]})
    refused(command,"scout",/Runner only/)
  }
  for (const command of ["pytest -s","python3 -m pytest -vv","pytest --tb=full"])
    for (const role of ["worker","runner"]) assert.deepEqual(runs(command,role),{text:command,checks:[]})
})
