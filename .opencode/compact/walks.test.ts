import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import path from "node:path"
import { after, test } from "node:test"
import { checkInspection, type Walk } from "./shell-guard.ts"
import { boundWalks } from "./walks.ts"

const outer = realpathSync(mkdtempSync(path.join(tmpdir(), "walks-")))
after(() => rmSync(outer, {recursive: true}))
const root = path.join(outer, "repo")
const git = (...args: string[]) => execFileSync("git", ["-C", root, ...args], {stdio: ["ignore", "pipe", "ignore"]})
const put = (name: string, text = "fn needle() {}\n") => {
  mkdirSync(path.dirname(path.join(root, name)), {recursive: true})
  writeFileSync(path.join(root, name), text)
}
mkdirSync(root)
git("init", "-q")
put(".gitignore", "target/\n/out/\nnode_modules/\n")
for (const name of ["crates/net/src/a.rs", "crates/net/src/tests.rs", "libs/b.rs", "top.rs"]) put(name)
put("app/index.txt", "")
git("add", "-A")
for (const name of ["target/debug/gen.rs", "app/node_modules/x/y.rs"]) put(name)

const bound = async (command: string, cwd = root) => {
  const walks: Walk[] = []
  const verdict = checkInspection("shell", {command}, true, walks)
  if (verdict.blocked) throw new Error(verdict.reason)
  return boundWalks(command, walks, {cwd})
}
const found = (command: string) => execFileSync("bash", ["-c", command], {cwd: root, encoding: "utf8"}).trim().split("\n").filter(Boolean).sort()

test("answers a search below a folder that the command itself went to", async () => {
  for (const command of [
    'cd crates/net/src; grep -rn "needle\\|other" --include=*.rs . | grep -v tests',
    'cd crates; cat net/src/a.rs; cd net/src; cat a.rs; grep -rn "fn a\\|needle" --include=*.rs .. ../../../libs | grep -v tests | head -60',
    `cd ${root}/crates/net/src; ls . ; grep -rn "needle" --include=*.rs . | grep -v tests`,
    'cd crates/net/src && grep -rn "needle" .. ../../ 2>/dev/null | head; sed -n 1,2p a.rs',
    'cd crates/net/src && grep -rn "needle" --include=*.rs . ../../../libs 2>/dev/null | grep -v "/tests" | head -80',
    "cd crates/net/src && grep -rn needle", "cd crates && grep -rn -A 3 -e needle", "cd crates && grep -rn needle *",
  ]) {
    assert.deepEqual(await bound(command), {command, skipped: []}, command)
    assert.ok(found(command).length > 0, command)
  }
})

test("from the top, leaves out what Git ignores and says so", async () => {
  const command = "cat top.rs; grep -n needle -B3 top.rs; grep -rn needle --include=*.rs . ; egrep -rl needle | sort"
  const result = await bound(command)
  assert.equal(result.command, "cat top.rs; grep -n needle -B3 top.rs; grep --exclude-dir=.git --exclude-dir=node_modules --exclude-dir=target -rn needle --include=*.rs . ; " +
    "egrep --exclude-dir=.git --exclude-dir=node_modules --exclude-dir=target -rl needle | sort")
  assert.deepEqual(result.skipped, ["node_modules", "target"])
  const all = ["crates/net/src/a.rs", "crates/net/src/tests.rs", "libs/b.rs", "top.rs"]
  assert.deepEqual(found((await bound("grep -rl needle .")).command), all.map(name => `./${name}`))
  assert.deepEqual(found((await bound("grep -rl needle *")).command), all)
  assert.deepEqual(found((await bound("cd libs; grep -rl needle ..")).command), all.map(name => `../${name}`))
  assert.deepEqual(found((await bound(`cd ${root} && grep -rl needle`)).command), all)
  assert.deepEqual(found((await bound("cd app; grep -rl needle .")).command + "; true"), [])
  // The folder is missing, so the search would run at the top.
  assert.match((await bound("cd nowhere; grep -rn needle .")).command, /--exclude-dir=target/)
})

test("refuses what it cannot bound, and everything else the guard refuses", async () => {
  for (const command of [
    "grep -rn needle ..", "cd crates && grep -rn needle ../..", "cd .. && grep -rn needle .", "grep -rn needle /", "grep -rn needle ~",
    "cd $X && grep -rn needle .", "(cd crates; grep -rn needle .)", "echo $(grep -rn needle .)", "sudo grep -rn needle .", "grep -rn", "grep needle",
    "cd crates; grep -rn needle . > out", "cd crates; grep -rn needle . && less a", "cd crates; grep -rn needle . | xargs rg --pre x",
    "cd crates; grep -rn needle . ; cargo test | tail -3", "cd crates; grep -rn needle . | sudo cat x", "cd crates; grep -rn needle . ; find . -delete",
    "ack needle", "cd crates; rg -uu needle", "cd crates; bin/agent run -- cargo test; grep -rn needle .",
  ]) {
    await assert.rejects(bound(command), /Use bin\/agent|Change files|without a pipe|Runner only|git ls-files/, command)
  }
  // A name filled in from a variable moves the text, so nothing can be added.
  await assert.rejects(bound("P=needle; F=.; grep -rn $P $F"), /Use bin\/agent find/)
  const typed = "F=.; grep -rn needle --include=*.rs $F"
  assert.deepEqual(await bound(typed), {command: typed, skipped: []})
  // A worktree inside a checkout may not climb out into it.
  execFileSync("git", ["init", "-q", path.join(root, "target/tree")])
  await assert.rejects(bound("grep -rn needle ..", path.join(root, "target/tree")), /Use bin\/agent find/)
  // Sibling checkout and symlink escape out of the checkout are also refused.
  const sibling = path.join(outer, "sibling")
  mkdirSync(sibling)
  execFileSync("git", ["init", "-q", sibling])
  writeFileSync(path.join(sibling, "s.rs"), "fn needle() {}\n")
  await assert.rejects(bound("cd ../sibling && grep -rn needle ."), /Use bin\/agent find/)
  const linkDir = path.join(root, "escape-link")
  const { symlinkSync } = await import("node:fs")
  symlinkSync(sibling, linkDir)
  try {
    await assert.rejects(bound("cd escape-link && grep -rn needle ."), /Use bin\/agent find/)
  } finally {
    rmSync(linkDir, {force: true})
  }
  // Without Git nothing says what to leave out.
  await assert.rejects(bound("grep -rn needle .", outer), /Use bin\/agent find/)
})

test("keeps a folder that shares its name with files of the project", async () => {
  put("out/gen.rs")
  put("crates/net/out/kept.rs")
  try {
    // Not added to Git yet, and not ignored either.
    await assert.rejects(bound("grep -rn needle ."), /Use bin\/agent find/)
    const {command, skipped} = await bound("grep -rl needle --include=*.rs .")
    assert.deepEqual(skipped, ["node_modules", "target"])
    assert.ok(found(command).includes("./crates/net/out/kept.rs"))
  } finally {
    rmSync(path.join(root, "out"), {recursive: true, force: true})
    rmSync(path.join(root, "crates/net/out"), {recursive: true, force: true})
  }
})
