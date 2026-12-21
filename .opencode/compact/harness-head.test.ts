import assert from "node:assert/strict"
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs"
import os from "node:os"
import path from "node:path"
import { test } from "node:test"
import { readGitHeadQuick } from "./harness-head.ts"

const withTempDir = (fn: (dir: string) => void): void => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "harness-head-"))
  try {
    fn(dir)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}

test("readGitHeadQuick reads loose ref", () => {
  withTempDir((dir) => {
    mkdirSync(path.join(dir, ".git", "refs", "heads"), { recursive: true })
    writeFileSync(path.join(dir, ".git", "HEAD"), "ref: refs/heads/main\n")
    writeFileSync(path.join(dir, ".git", "refs", "heads", "main"), "1111111aaaaaaa\n")
    assert.equal(readGitHeadQuick(dir), "1111111aaaaaaa")
  })
})

test("readGitHeadQuick falls back to packed-refs when loose ref is absent", () => {
  withTempDir((dir) => {
    mkdirSync(path.join(dir, ".git"), { recursive: true })
    writeFileSync(path.join(dir, ".git", "HEAD"), "ref: refs/heads/main\n")
    writeFileSync(
      path.join(dir, ".git", "packed-refs"),
      "# pack-refs with: peeled fully-peeled sorted\n2222222bbbbbbb refs/heads/main\n^3333333ccccccc\n",
    )
    assert.equal(readGitHeadQuick(dir), "2222222bbbbbbb")
  })
})

test("readGitHeadQuick supports submodule .git file + commondir + packed-refs", () => {
  withTempDir((dir) => {
    const common = path.join(dir, "common-git")
    const wt = path.join(common, "worktrees", "sub")
    const work = path.join(dir, "work")
    mkdirSync(wt, { recursive: true })
    mkdirSync(work, { recursive: true })
    writeFileSync(path.join(work, ".git"), `gitdir: ${wt}\n`)
    writeFileSync(path.join(wt, "commondir"), "../..\n")
    writeFileSync(path.join(wt, "HEAD"), "ref: refs/heads/main\n")
    writeFileSync(path.join(common, "packed-refs"), "4444444ddddddd refs/heads/main\n")
    assert.equal(readGitHeadQuick(work), "4444444ddddddd")
  })
})

test("readGitHeadQuick supports detached HEAD and returns null on missing .git", () => {
  withTempDir((dir) => {
    assert.equal(readGitHeadQuick(dir), null)
    mkdirSync(path.join(dir, ".git"), { recursive: true })
    writeFileSync(path.join(dir, ".git", "HEAD"), "5555555eeeeeee\n")
    assert.equal(readGitHeadQuick(dir), "5555555eeeeeee")
  })
})
