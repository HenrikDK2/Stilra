import assert from "node:assert/strict"
import { spawnSync } from "node:child_process"
import { mkdtempSync, readFileSync, rmSync, symlinkSync, utimesSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import path from "node:path"
import { test } from "node:test"
import { Archive, callID, captureKind } from "./receipts.ts"

test("callID extracts the first non-empty string identifier", () => {
  assert.equal(callID({ callID: "a", id: "b" }), "a")
  assert.equal(callID({ toolCallId: "c" }), "c")
  assert.equal(callID({ tool_use_id: "d" }), "d")
  assert.equal(callID({ id: "" }), undefined)
  assert.equal(callID({}), undefined)
})

test("captureKind distinguishes host truncation markers from plain prose mentioning truncated", () => {
  assert.equal(captureKind({ status: "completed" }, "const truncated = false\nreturn truncated\n"), "host")
  assert.equal(captureKind({ status: "completed" }, "line 1\n[output truncated to 4096 bytes]"), "partial")
  assert.equal(captureKind({ status: "completed" }, "line 1\nOutput saved to /tmp/out.txt"), "partial")
  assert.equal(captureKind({ status: "completed", result: { metadata: { truncated: true } } }, "ok"), "partial")
  assert.equal(captureKind({ status: "completed", result: { metadata: { complete: false } } }, "ok"), "partial")
  assert.equal(captureKind({ status: "completed", result: { metadata: { outputPath: "/tmp/x" } } }, "ok"), "partial")
})

test("Archive appends, deduplicates, verifies framing, and rejects corrupted bytes", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "receipts-"))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const file = path.join(dir, "s.jsonl")
  const archive = new Archive()
  const base = {
    ts: "2026-01-01T00:00:00Z",
    worktree: dir,
    sessionID: "sess-1",
    tool: "shell",
    args: "{}",
    failed: false,
    capture: "host" as const,
  }
  const out = "alpha\nbeta\n".repeat(100)
  const id = await archive.append(file, { ...base, callID: "c1", chars: out.length, output: out })
  assert.ok(id && /^[a-f0-9]{32}$/.test(id))
  assert.equal(archive.resolve("sess-1", { tool: "shell", callID: "c1" }, out), id)
  assert.equal(archive.resolve("sess-1", { tool: "shell", callID: "c1" }, out + "x"), undefined)
  // Corrupting the file invalidates cached receipt resolution.
  writeFileSync(file, "not-the-same\n")
  assert.equal(archive.resolve("sess-1", { tool: "shell", callID: "c1" }, out), undefined)
})

test("captureKind trusts explicit truncated===false when no partial flags exist", () => {
  const prose = "line 1\n// [output truncated to 4096 bytes]\n// output saved to /tmp/fake"
  assert.equal(captureKind({ status: "completed", result: { metadata: { truncated: false } } }, prose), "host")
  assert.equal(captureKind({ status: "completed", result: { truncated: false } }, prose), "host")
  assert.equal(captureKind({ status: "completed", result: { metadata: { truncated: false, partial: true } } }, prose), "partial")
  assert.equal(captureKind({ status: "completed", result: { metadata: { truncated: false, complete: false } } }, prose), "partial")
  assert.equal(captureKind({ status: "completed", result: { metadata: { truncated: false, outputPath: "/tmp/x" } } }, prose), "partial")
  assert.equal(captureKind({ status: "completed" }, prose), "partial")
})

test("Archive.append prepends LF after an unterminated trailing line and verifies receipt", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "receipts-torn-"))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const file = path.join(dir, "s.jsonl")
  writeFileSync(file, '{"torn":true')
  const archive = new Archive()
  const out = "recovered line\n".repeat(40)
  const id = await archive.append(file, {
    ts: "2026-01-01T00:00:00Z",
    worktree: dir,
    sessionID: "sess-torn",
    tool: "read",
    args: "{}",
    failed: false,
    capture: "host",
    callID: "c-torn",
    chars: out.length,
    output: out,
  })
  assert.ok(id && /^[a-f0-9]{32}$/.test(id))
  assert.equal(archive.resolve("sess-torn", { tool: "read", callID: "c-torn" }, out), id)
})

test("Archive refuses symlinks, rejects dot sessionIDs, and preserves concurrent cross-instance receipts", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "receipts-sec-"))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const victim = path.join(dir, "victim.txt")
  const link = path.join(dir, "link.jsonl")
  writeFileSync(victim, "keep-me\n")
  symlinkSync(victim, link)

  const archiveA = new Archive()
  const archiveB = new Archive()
  const base = {
    ts: "2026-01-01T00:00:00Z",
    worktree: dir,
    sessionID: "sess-sec",
    tool: "shell",
    args: "{}",
    failed: false,
    capture: "host" as const,
  }
  await assert.rejects(archiveA.append(link, { ...base, callID: "sym", chars: 2, output: "hi" }))
  assert.equal(readFileSync(victim, "utf8"), "keep-me\n")

  const file = path.join(dir, "shared.jsonl")
  assert.equal(await archiveA.append(file, { ...base, sessionID: ".", callID: "dot1", chars: 2, output: "hi" }), undefined)
  assert.equal(await archiveA.append(file, { ...base, sessionID: "..", callID: "dot2", chars: 2, output: "hi" }), undefined)

  // Concurrent writes across separate Archive instances must all return valid, resolvable receipts.
  const shared = path.join(dir, "concurrent.jsonl")
  writeFileSync(shared, '{"partial":true')
  const jobs = Array.from({ length: 12 }, (_, idx) => {
    const inst = idx % 2 === 0 ? archiveA : archiveB
    const call = `c-${idx}`
    const output = `row-${idx}\n`.repeat(10)
    return inst.append(shared, { ...base, callID: call, chars: output.length, output }).then(id => ({ inst, call, output, id }))
  })
  const results = await Promise.all(jobs)
  for (const { inst, call, output, id } of results) {
    assert.ok(id && /^[a-f0-9]{32}$/.test(id), `missing receipt for ${call}`)
    assert.equal(inst.resolve(base.sessionID, { tool: "shell", callID: call }, output), id, `resolve failed for ${call}`)
  }
  const lines = readFileSync(shared, "utf8").trim().split("\n")
  assert.equal(lines.length, 13)
})

test("Archive reclaims stale lockfiles from dead PIDs or expired mtimes and resolve rejects FIFOs safely", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "receipts-stale-"))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const file = path.join(dir, "s.jsonl")
  const lockFile = `${file}.lock`
  const archive = new Archive()
  const base = {
    ts: "2026-01-01T00:00:00Z",
    worktree: dir,
    sessionID: "sess-stale",
    tool: "shell",
    args: "{}",
    failed: false,
    capture: "host" as const,
  }

  // Dead PID lockfile should be reclaimed immediately.
  const dead = spawnSync(process.execPath, ["-e", ""])
  assert.ok(dead.pid)
  writeFileSync(lockFile, `${dead.pid}\n`)
  const id1 = await archive.append(file, { ...base, callID: "dead-pid", chars: 4, output: "done" })
  assert.ok(id1 && /^[a-f0-9]{32}$/.test(id1))

  // Expired lockfile (mtime > 5s ago, live PID or empty) should also be reclaimed.
  writeFileSync(lockFile, `${process.pid}\n`)
  const old = new Date(Date.now() - 10_000)
  utimesSync(lockFile, old, old)
  const id2 = await archive.append(file, { ...base, callID: "old-lock", chars: 4, output: "next" })
  assert.ok(id2 && /^[a-f0-9]{32}$/.test(id2))

  // FIFO swapped in at archive path must fail resolve() immediately without blocking.
  rmSync(file)
  const fifo = spawnSync("mkfifo", [file])
  assert.equal(fifo.status, 0)
  assert.equal(archive.resolve(base.sessionID, { tool: "shell", callID: "old-lock" }, "next"), undefined)
})

test("a whole page of a longer file is complete evidence; every other cut result is not", () => {
  const page = "Read file a.ts, lines 5-7\n5: x\n6: // [output truncated to 4096 bytes]\n7: z"
  const footer = "\n[Output truncated. Continue reading with offset: 8]"
  const kind = (output: string, metadata: object = {}, rest: object = {}, tool: string | undefined = "read") =>
    captureKind({ tool, status: "completed", ...rest, result: { content: [], metadata: { truncated: true, ...metadata }, ...(rest as any).result } }, output)
  for (const output of [page, page + footer]) {
    assert.equal(kind(output), "host")
    assert.equal(kind(output, { truncated: false }), "host")
    for (const flag of [{ partial: true }, { complete: false }, { outputPath: "/tmp/x" }, { fullOutputPath: "/tmp/x" }]) {
      assert.equal(kind(output, flag), "partial", JSON.stringify(flag))
      assert.equal(kind(output, {}, flag), "partial")
      assert.equal(kind(output, {}, { result: flag }), "partial")
      assert.equal(kind(output, {}, { result: { output: flag } }), "partial")
      assert.equal(kind(output, {}, { output: { metadata: flag } }), "partial")
    }
    assert.equal(kind(output, {}, {}, "shell"), "partial")
    assert.equal(kind(output, {}, {}, "webfetch"), "partial")
  }
  for (const output of [page.replace("5-7", "5-8"), page + footer.replace("8]", "9]"), page + "\n[cut]", "ok"]) assert.equal(kind(output), "partial")
})

test("captureKind prefilter skips heavy truncation regex on plain outputs and preserves case-insensitive detection", () => {
  const pad = "normal output row\n".repeat(500)
  let heavyCalls = 0
  const origTest = RegExp.prototype.test
  RegExp.prototype.test = function (this: RegExp, input: string) {
    if (this.source.includes("output truncated")) heavyCalls++
    return origTest.call(this, input)
  }
  try {
    assert.equal(captureKind({ status: "completed" }, pad), "host")
  } finally {
    RegExp.prototype.test = origTest
  }
  assert.equal(heavyCalls, 0)
  assert.equal(captureKind({ status: "completed" }, `${pad}Output Truncated\n`), "partial")
  assert.equal(captureKind({ status: "completed" }, `${pad}[PARTIAL TRUNCATED]\n`), "partial")
  assert.equal(captureKind({ status: "completed" }, `${pad}full OUTPUT SAVED TO /tmp/x.log\n`), "partial")
  assert.equal(captureKind({ status: "completed" }, `${pad}truncated after 1234 bytes\n`), "partial")
})
