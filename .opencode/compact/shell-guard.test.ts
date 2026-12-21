import assert from "node:assert/strict"
import { test } from "node:test"
import { checkShellCommand, checkInspection, wrappedCargo } from "./shell-guard.ts"

test("blocks cat, sed, head, tail in command positions", () => {
  const blocked = [
    "cat README.md",
    "sed -n '1,10p' file.txt",
    "head -n 20 foo.rs",
    "tail -f app.log",
    "git status | head -n 5",
    "ls -la; cat foo.txt",
    "true && sed 's/a/b/' x",
    "false || tail -n 10 log",
    "echo $(cat secret.txt)",
    "echo \"prefix $(head -n 1 file)\"",
    "echo `tail -n 1 file`",
    "FOO=1 cat bar.txt",
    'FOO="1" cat file',
    "FOO='1' cat file",
    "/usr/bin/cat bar.txt",
    "env cat bar.txt",
    "env -u FOO cat file",
    "env -C /tmp FOO='1' cat file",
    "nice -n 10 cat file",
    "timeout 5 cat file",
    "timeout -s KILL 5 head -n 1 file",
    "xargs -n 1 cat",
    "< file cat",
    "> /dev/null cat file",
    "2>/dev/null cat file",
    "2>&1 cat file",
    "git log\nhead -n 5",
    "(cat a.txt)",
  ]
  for (const cmd of blocked) {
    const res = checkShellCommand(cmd)
    assert.equal(res.blocked, true, `expected blocked: ${cmd}`)
  }
})

test("allows cat, sed, head, tail when used as arguments, commit messages, or test names", () => {
  const allowed = [
    'git commit -m "fix cat and head handling in shell guard"',
    "git commit -m 'replace sed/tail globs with token parser'",
    "cargo test test_head_and_tail_latency",
    "bin/agent find 'cat|sed|head|tail' .opencode/",
    "git rev-parse HEAD",
    "git diff --stat origin/main...HEAD",
    "echo 'do not run $(cat foo) in single quotes'",
    "bin/agent read src/cat.rs 1 40",
    "ls -la ./tail_dir/head_file",
    "nice -n 10 echo head",
    "env -u FOO echo cat",
    "< file printf tail",
    "2>/dev/null echo sed",
    "command -v cat",
    "command -V head",
  ]
  for (const cmd of allowed) {
    const res = checkShellCommand(cmd)
    assert.equal(res.blocked, false, `expected allowed: ${cmd}`)
  }
})

test("consumer inspection hook redirects searches without blocking review, full reads or tests", () => {
  for (const command of [
    "rg 'cat|sed|head|tail' .opencode/", "< file grep tail", "git grep needle",
    "git -C repo -c color.ui=false grep x", "echo ok && /usr/bin/rg x | wc",
    "git status | grep branch", "true; env grep foo", "echo $(find .)", "xargs -n 2 rg foo",
  ]) {
    const result = checkInspection("shell", {command})
    assert.ok(result.blocked && result.reason.includes("bin/agent"),command)
  }
  for (const tool of ["grep","glob"]) assert.ok(checkInspection(tool, {}).blocked)
  assert.equal(checkInspection("read", {path:"AGENTS.md"}).blocked,false)
  for (const command of [
    "git show abcd1234:file", "git diff abcd1234..1234abcd", "bin/agent find grep",
    "npm test -- --grep name", "sh scripts/test.sh", "git log --grep=foo", "command -v rg",
  ]) assert.equal(checkInspection("bash", {command}).blocked,false,command)
})

test("blocks command wrapper executing denied tools", () => {
  assert.equal(checkShellCommand("command cat README.md").blocked, true)
  assert.equal(checkShellCommand("command -p head -n 5 README.md").blocked, true)
})

test("absolute timeout keeps inspection and runner checks in command position", () => {
  const literal = "bin/agent run --format cargo-test -- cargo test --bins"
  assert.equal(wrappedCargo(literal), "cargo test --bins")
  for (const prefix of ["/usr/bin/timeout 5", "/usr/bin/timeout -s TERM -- 5s"]) {
    const command = `${prefix} ${literal}`
    assert.equal(wrappedCargo(command), undefined)
    const runner = checkInspection("shell", {command})
    assert.ok(runner.blocked && runner.command === "agent run", command)
    assert.ok(checkInspection("bash", {command: `${prefix} rg needle`}).blocked)
    assert.equal(checkShellCommand(`${prefix} echo rg`).blocked, false)
  }
})
