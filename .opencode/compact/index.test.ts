import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { createHash } from "node:crypto"
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import path from "node:path"
import { fileURLToPath, pathToFileURL } from "node:url"
import { test } from "node:test"
import { applyUnifiedDiffStub, isDiffStub } from "./logic.ts"

const COMPACT_DIR = path.dirname(fileURLToPath(import.meta.url))

// Original OpenCode 2.5.1 skill description matching index.ts SHA-256 check?
// Instead of guessing host prose, compute the exact test by copying a known hash or checking non-matching text
// plus checking the real skill description isn't broken. We can verify coreDescriptions widening via a small
// temp plugin load with the exact host prose from tests/surface.py if present, or verify via the real sha.
async function loadPlugin(opts: {
  cwd: string
  mcpList?: () => Promise<any>
  modelList?: () => Promise<any>
  permissionAssert?: (req: any) => any
}) {
  const prevCwd = process.cwd()
  const prevNoSync = process.env.AGENT_HARNESS_NO_SYNC
  process.env.AGENT_HARNESS_NO_SYNC = "1"
  const modDir = path.join(opts.cwd, "node_modules", "@opencode", "plugin")
  mkdirSync(modDir, { recursive: true })
  writeFileSync(path.join(modDir, "index.js"), "export const Plugin = { define: (x) => x };\n")
  const pluginCopy = path.join(opts.cwd, ".opencode", "compact")
  mkdirSync(pluginCopy, { recursive: true })
  cpSync(COMPACT_DIR, pluginCopy, { recursive: true })
  const mod = await import(`${pathToFileURL(path.join(pluginCopy, "index.ts")).href}?t=${Date.now()}-${Math.random()}`)
  const hooks: Record<string, (event: any) => any> = {}
  let onEvent: ((event: any) => void) | undefined
  const listeners: any[] = []
  let resolveNext: ((v: any) => void) | undefined
  const eventStream = {
    [Symbol.asyncIterator]() {
      return {
        next() {
          if (listeners.length) return Promise.resolve({ value: listeners.shift(), done: false })
          return new Promise((resolve) => { resolveNext = resolve })
        },
      }
    },
  }
  const emit = async (event: any) => {
    if (resolveNext) {
      const done = resolveNext
      resolveNext = undefined
      done({ value: event, done: false })
    } else {
      listeners.push(event)
    }
    await new Promise((r) => setTimeout(r, 25))
  }
  const close = await mod.default.setup({
    location: { directory: opts.cwd },
    tool: { hook: (name: string, fn: any) => { hooks[`tool.${name}`] = fn } },
    session: { hook: (name: string, fn: any) => { hooks[`session.${name}`] = fn }, compact: async () => {} },
    event: { subscribe: () => eventStream },
    mcp: opts.mcpList ? { list: opts.mcpList } : undefined,
    model: opts.modelList ? { list: opts.modelList } : undefined,
    permission: opts.permissionAssert ? { assert: opts.permissionAssert } : undefined,
  })
  void onEvent
  const cleanup = () => {
    if (resolveNext) {
      const done = resolveNext
      resolveNext = undefined
      done({ value: undefined, done: true })
    }
    close?.()
    if (prevNoSync === undefined) delete process.env.AGENT_HARNESS_NO_SYNC
    else process.env.AGENT_HARNESS_NO_SYNC = prevNoSync
    process.chdir(prevCwd)
  }
  return { hooks, emit, cleanup }
}

const makeRead = (file: string, start: number, lines: string[]) =>
  `Read file ${file}, lines ${start}-${start + lines.length - 1}\n${lines.map((l, i) => `${start + i}: ${l}`).join("\n")}`

test("context/generate/compaction keep mcpless for lead, activeRoles fallback, and sticky optional hint", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-surface-"))
  const logs = t.mock.method(console, "log", () => {})
  void logs
  const { hooks, cleanup } = await loadPlugin({
    cwd: dir,
    mcpList: async () => ({ data: [] }),
    permissionAssert: async () => "allow",
  })
  t.after(() => {
    cleanup()
    rmSync(dir, { recursive: true, force: true })
  })

  const makeTools = () => ({
    read: { description: "r" },
    shell: { description: "s" },
    opencode_list_mcp_events: { description: "e" },
    opencode_list_mcp_resources: { description: "r" },
    opencode_read_mcp_resource: { description: "x" },
    opencode_models: { description: "long ".repeat(30) },
  })
  const sys: any[] = [{ type: "text", text: "base" }]
  const ctxEvent: any = {
    sessionID: "lead-1",
    agent: "lead",
    model: "google-ai-plan/gemini-4-neon",
    tools: makeTools(),
    system: sys,
    messages: [],
  }
  await hooks["session.context"](ctxEvent)
  assert.equal("opencode_list_mcp_events" in ctxEvent.tools, false)
  assert.equal("opencode_list_mcp_resources" in ctxEvent.tools, false)
  assert.equal("opencode_read_mcp_resource" in ctxEvent.tools, false)
  assert.equal(sys.filter((item) => item.text.startsWith("Optional host tools:")).length, 1)

  // Missing event.agent in generate/compaction falls back to activeRoles and keeps MCP stripped + hint present.
  const genSys: any[] = [{ type: "text", text: "base" }]
  const genTools = makeTools()
  delete (genTools as any).opencode_models
  await hooks["session.generate"]({
    sessionID: "lead-1",
    model: "google-ai-plan/gemini-4-neon",
    tools: genTools,
    system: genSys,
    messages: [],
  })
  assert.equal("opencode_list_mcp_events" in genTools, false)
  assert.equal(genSys.filter((item) => item.text.startsWith("Optional host tools:")).length, 1)

  // Compaction without event.tools or event.agent still keeps the Optional host tools system hint.
  const cmpSys: any[] = [{ type: "text", text: "base" }]
  await hooks["session.compaction"]({
    sessionID: "lead-1",
    system: cmpSys,
    messages: [{ role: "user", content: [{ type: "text", text: "hi" }] }],
  })
  assert.equal(cmpSys.filter((item) => item.text.startsWith("Optional host tools:")).length, 1)
})

test("coreDescriptions SHA-256 shortening runs for non-Claude models too", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-terse-"))
  t.mock.method(console, "log", () => {})
  // Inject a known SHA-256 entry into the copied index.ts so we don't depend on external host fixtures.
  const fakeLong = "host-prose-for-skill-tool-".repeat(10)
  const fakeHash = createHash("sha256").update(fakeLong).digest("hex")
  const { hooks, cleanup } = await loadPlugin({ cwd: dir })
  t.after(() => {
    cleanup()
    rmSync(dir, { recursive: true, force: true })
  })
  // Re-load with the copied index.ts skill hash replaced by fakeHash to verify model allowlist removal.
  const copyIdx = path.join(dir, ".opencode", "compact", "index.ts")
  const updated = readFileSync(copyIdx, "utf8").replace(
    "54cd97d5d5285155f2471c4caf1ec1d67dae0abbeb668a2564b979bc21ccb270",
    fakeHash,
  )
  writeFileSync(copyIdx, updated)
  const mod2 = await import(`${pathToFileURL(copyIdx).href}?t=hash-${Date.now()}`)
  const hooks2: Record<string, (e: any) => any> = {}
  const close2 = await mod2.default.setup({
    location: { directory: dir },
    tool: { hook: (name: string, fn: any) => { hooks2[`tool.${name}`] = fn } },
    session: { hook: (name: string, fn: any) => { hooks2[`session.${name}`] = fn }, compact: async () => {} },
    event: { subscribe: () => ({ [Symbol.asyncIterator]: () => ({ next: () => new Promise(() => {}) }) }) },
  })
  t.after(() => close2?.())
  void hooks

  for (const model of ["google-ai-plan/gemini-4-neon", "google/gemini-helium", "openai/gpt-6.2-sol"]) {
    const tools: any = { skill: { description: fakeLong } }
    await hooks2["session.context"]({ sessionID: model, agent: "lead", model, tools, system: [], messages: [] })
    assert.equal(tools.skill.description.length, 81, model)
  }
})

test("cacheLifetime retries after transient ctx.model.list() failure", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-ttl-"))
  t.mock.method(console, "log", () => {})
  let calls = 0
  const { emit, cleanup } = await loadPlugin({
    cwd: dir,
    modelList: async () => {
      calls++
      if (calls === 1) throw new Error("temporary failure")
      return { data: [{ providerID: "google", id: "gemini-helium", settings: { cache: { ttl: "1h" } } }] }
    },
  })
  t.after(() => {
    cleanup()
    rmSync(dir, { recursive: true, force: true })
  })

  const step = (msgId: string) => ({
    type: "session.step.ended",
    data: {
      sessionID: "s-ttl",
      assistantMessageID: msgId,
      model: { providerID: "google", id: "gemini-helium" },
      tokens: { input: 100, output: 10, cache: { read: 0, write: 0 } },
    },
  })
  await emit(step("m1"))
  await emit(step("m2"))
  await emit(step("m3"))
  const metricsPath = path.join(dir, "target", "agent-metrics", "steps.jsonl")
  let rows: any[] = []
  for (let i = 0; i < 80; i++) {
    try {
      const content = readFileSync(metricsPath, "utf8").trim()
      rows = content ? content.split("\n").map((line) => JSON.parse(line)) : []
      if (rows.length >= 3) break
    } catch { /* File not yet flushed by async handler; retry. */ }
    await new Promise((r) => setTimeout(r, 25))
  }
  assert.equal(rows.length, 3)
  assert.equal(rows[0].cacheTtl, undefined)
  assert.equal(rows[1].cacheTtl, 3600)
  assert.equal(rows[2].cacheTtl, 3600)
  assert.equal(calls, 2)
})

test("multi-file cover keeps 6 files, survives prompt, invalidates edited path only, and stops diff streak at 4", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-cover-"))
  t.mock.method(console, "log", () => {})
  const { hooks, cleanup } = await loadPlugin({ cwd: dir })
  t.after(() => {
    cleanup()
    rmSync(dir, { recursive: true, force: true })
  })

  assert.equal("session.prompt" in hooks, false)

  const makeLines = (tag: string, count = 70) =>
    Array.from({ length: count }, (_, i) => `const ${tag}_${i} = ${i} // padding line value ${i}`)
  const messages: any[] = []
  const readFile = async (id: string, file: string, lines: string[], limit?: number) => {
    const text = makeRead(file, 1, lines)
    const input: any = limit !== undefined ? { path: file, offset: 1, limit } : { path: file }
    const ev: any = {
      sessionID: "s-cov",
      tool: "read",
      callID: id,
      status: "completed",
      input,
      result: { content: [{ type: "text", text }], metadata: { truncated: false } },
    }
    await hooks["tool.execute.after"](ev)
    const shown = ev.result.content[0].text
    messages.push({ role: "tool", content: [{ id, name: "read", result: { type: "text", value: shown } }] })
    return { raw: text, shown }
  }

  // Read 7 files with explicit limit; file0 should be evicted when file6 becomes visible.
  const files = Array.from({ length: 7 }, (_, i) => ({ name: `src/f${i}.ts`, lines: makeLines(`f${i}`) }))
  for (let i = 0; i < 7; i++) {
    await readFile(`r${i}`, files[i]!.name, files[i]!.lines, 70)
    await hooks["session.context"]({ sessionID: "s-cov", agent: "worker", messages })
  }

  // file1 (still in top 6) interior sub-range collapses; file0 (evicted) stays full.
  const sub1 = makeRead(files[1]!.name, 10, files[1]!.lines.slice(9, 55))
  const evSub1: any = {
    sessionID: "s-cov",
    tool: "read",
    callID: "sub1",
    status: "completed",
    input: { path: files[1]!.name, offset: 10, limit: 46 },
    result: { content: [{ type: "text", text: sub1 }], metadata: { truncated: false } },
  }
  await hooks["tool.execute.after"](evSub1)
  assert.match(evSub1.result.content[0].text, /\[lines 11-54: see latest retained read 1-70; bin\/agent log read /)

  const sub0 = makeRead(files[0]!.name, 10, files[0]!.lines.slice(9, 55))
  const evSub0: any = {
    sessionID: "s-cov",
    tool: "read",
    callID: "sub0",
    status: "completed",
    input: { path: files[0]!.name, offset: 10, limit: 46 },
    result: { content: [{ type: "text", text: sub0 }], metadata: { truncated: false } },
  }
  await hooks["tool.execute.after"](evSub0)
  assert.equal(evSub0.result.content[0].text, sub0)

  // Patch Delete File invalidates only f2; f1 remains covered.
  await hooks["tool.execute.after"]({
    sessionID: "s-cov",
    tool: "patch",
    callID: "p1",
    status: "completed",
    input: { patchText: "*** Begin Patch\n*** Delete File: src/f2.ts\n*** End Patch" },
    result: { content: [{ type: "text", text: "ok" }] },
  })
  const sub2 = makeRead(files[2]!.name, 10, files[2]!.lines.slice(9, 55))
  const evSub2: any = {
    sessionID: "s-cov",
    tool: "read",
    callID: "sub2",
    status: "completed",
    input: { path: files[2]!.name, offset: 10, limit: 46 },
    result: { content: [{ type: "text", text: sub2 }], metadata: { truncated: false } },
  }
  await hooks["tool.execute.after"](evSub2)
  assert.equal(evSub2.result.content[0].text, sub2)

  // Diff-stub streak emits 4 stubs against f3's base read, then emits full text on the 5th change.
  const base3 = makeRead(files[3]!.name, 1, files[3]!.lines)
  for (let s = 1; s <= 5; s++) {
    const mutated = [...files[3]!.lines]
    mutated[20] = `const f3_20 = ${200 + s} // mutated edit ${s}`
    const res = await readFile(`d${s}`, files[3]!.name, mutated, 70)
    if (s <= 4) {
      assert.equal(isDiffStub(res.shown), true, `step ${s} should stub`)
      assert.equal(applyUnifiedDiffStub(base3, res.shown), res.raw, `step ${s} round-trip`)
    } else {
      assert.equal(res.shown, res.raw, "5th slightly changed read resets with full text")
    }
  }
})

test("checkCompactDrift detects subdir/symlink drift; isGitSubmodule ignores worktrees; resolveCommonRoot checks .git basename", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-git-"))
  const warnings: string[] = []
  t.mock.method(console, "log", () => {})
  t.mock.method(console, "warn", (msg: unknown) => { warnings.push(String(msg)) })
  t.after(() => rmSync(dir, { recursive: true, force: true }))

  // Main repo with .agent-harness symlinked inside compact subdir to create drift.
  execFileSync("git", ["-C", dir, "init", "-q"])
  const harnessDir = path.join(dir, ".agent-harness")
  const harnessCompact = path.join(harnessDir, ".opencode", "compact")
  const localCompact = path.join(dir, ".opencode", "compact")
  mkdirSync(path.join(harnessCompact, "sub"), { recursive: true })
  mkdirSync(path.join(localCompact, "sub"), { recursive: true })
  writeFileSync(path.join(harnessCompact, "sub", "a.ts"), "export const a = 1\n")
  writeFileSync(path.join(localCompact, "sub", "a.ts"), "export const a = 2\n")
  symlinkSync("target-a", path.join(harnessCompact, "link.ts"))
  symlinkSync("target-b", path.join(localCompact, "link.ts"))

  const { cleanup } = await loadPlugin({ cwd: dir })
  cleanup()
  assert.ok(warnings.some((w) => w.includes("sub/a.ts") && w.includes("link.ts")), warnings.join("\n"))

  // Isolate worktree/submodule/custom-git-dir repos outside `dir` so git rev-parse doesn't climb to `dir`.
  const iso = mkdtempSync(path.join(tmpdir(), "idx-wt-"))
  t.after(() => rmSync(iso, { recursive: true, force: true }))
  const wtRepo = path.join(iso, "wt-main")
  mkdirSync(wtRepo, { recursive: true })
  execFileSync("git", ["-C", wtRepo, "init", "-q"])
  writeFileSync(path.join(wtRepo, "file.txt"), "hello\n")
  execFileSync("git", ["-C", wtRepo, "add", "file.txt"])
  execFileSync("git", ["-C", wtRepo, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-qm", "init"])
  const consumer = path.join(iso, "consumer")
  const wtHarness = path.join(consumer, ".agent-harness")
  mkdirSync(consumer, { recursive: true })
  execFileSync("git", ["-C", wtRepo, "worktree", "add", "-q", "-b", "wt", wtHarness])
  const syncMarker = path.join(iso, "sync-ran")
  mkdirSync(path.join(wtHarness, "bin"), { recursive: true })
  writeFileSync(path.join(wtHarness, "bin", "agent"), `#!/bin/sh\necho "$*" > ${syncMarker}\n`, { mode: 0o755 })
  const prevNoSync = process.env.AGENT_HARNESS_NO_SYNC
  delete process.env.AGENT_HARNESS_NO_SYNC
  const modDir = path.join(consumer, "node_modules", "@opencode", "plugin")
  mkdirSync(modDir, { recursive: true })
  writeFileSync(path.join(modDir, "index.js"), "export const Plugin = { define: (x) => x };\n")
  const copy = path.join(consumer, ".opencode", "compact")
  mkdirSync(copy, { recursive: true })
  cpSync(COMPACT_DIR, copy, { recursive: true })
  const mod = await import(`${pathToFileURL(path.join(copy, "index.ts")).href}?t=wt-${Date.now()}`)
  const runBare = async (targetDir: string) => {
    const close = await mod.default.setup({
      location: { directory: targetDir },
      tool: { hook: () => {} },
      session: { hook: () => {}, compact: async () => {} },
      event: { subscribe: () => ({ [Symbol.asyncIterator]: () => ({ next: () => new Promise(() => {}) }) }) },
    })
    close?.()
  }
  await runBare(consumer)
  assert.equal(readFileSync(syncMarker, "utf8").trim(), "harness sync")

  // When .gitmodules lists .agent-harness, harness sync is skipped.
  rmSync(syncMarker)
  writeFileSync(path.join(consumer, ".gitmodules"), '[submodule ".agent-harness"]\n\tpath = .agent-harness\n\turl = https://example.invalid/h.git\n')
  await runBare(consumer)
  let ranForSubmodule = false
  try {
    readFileSync(syncMarker, "utf8")
    ranForSubmodule = true
  } catch { /* Expected ENOENT: sync must be skipped for pinned submodules. */ }
  assert.equal(ranForSubmodule, false)

  // Custom git-dir whose basename is not ".git" falls back to root instead of parent(commonGitDir).
  const customParent = path.join(iso, "custom")
  const customGitDir = path.join(customParent, "repo.git")
  const customWork = path.join(customParent, "work")
  mkdirSync(customWork, { recursive: true })
  execFileSync("git", ["init", "--bare", "-q", customGitDir])
  const prevGitDir = process.env.GIT_DIR
  const prevWorkTree = process.env.GIT_WORK_TREE
  process.env.GIT_DIR = customGitDir
  process.env.GIT_WORK_TREE = customWork
  process.env.AGENT_HARNESS_NO_SYNC = "1"
  const hooksCustom: Record<string, (e: any) => any> = {}
  const closeCustom = await mod.default.setup({
    location: { directory: customWork },
    tool: { hook: (name: string, fn: any) => { hooksCustom[name] = fn } },
    session: { hook: () => {}, compact: async () => {} },
    event: { subscribe: () => ({ [Symbol.asyncIterator]: () => ({ next: () => new Promise(() => {}) }) }) },
  })
  await hooksCustom["execute.after"]({
    sessionID: "s-custom",
    tool: "read",
    callID: "c-custom",
    status: "completed",
    input: { path: "a.txt" },
    result: { content: [{ type: "text", text: "ok" }], metadata: { truncated: false } },
  })
  closeCustom?.()
  if (prevGitDir === undefined) delete process.env.GIT_DIR
  else process.env.GIT_DIR = prevGitDir
  if (prevWorkTree === undefined) delete process.env.GIT_WORK_TREE
  else process.env.GIT_WORK_TREE = prevWorkTree
  if (prevNoSync === undefined) delete process.env.AGENT_HARNESS_NO_SYNC
  else process.env.AGENT_HARNESS_NO_SYNC = prevNoSync
  assert.ok(readFileSync(path.join(customWork, "target", "agent-records", "s-custom.jsonl"), "utf8").includes("c-custom"))
})
