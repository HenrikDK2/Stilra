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

const memoryStorage = () => {
  const rows = new Map<string, any>()
  return {
    rows,
    get: async (key: string) => rows.get(key),
    set: async (key: string, value: any) => void rows.set(key, JSON.parse(JSON.stringify(value))),
    remove: async (key: string) => void rows.delete(key),
    scan: async ({ prefix }: { prefix: string }) =>
      ({ entries: [...rows].filter(([key]) => key.startsWith(prefix)).map(([key, value]) => ({ key, value })) }),
  }
}

async function loadPlugin(opts: {
  cwd: string
  mcpList?: () => Promise<any>
  modelList?: () => Promise<any>
  permissionAssert?: (req: any) => any
  storage?: ReturnType<typeof memoryStorage>
  parentOf?: Record<string, string>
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
    session: { hook: (name: string, fn: any) => { hooks[`session.${name}`] = fn }, compact: async () => {},
      get: async ({ sessionID }: { sessionID: string }) => ({ fork: { sessionID: opts.parentOf?.[sessionID] } }) },
    event: { subscribe: () => eventStream },
    storage: opts.storage,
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
  return { hooks, emit, cleanup, maxCoverFiles: mod.MAX_COVER_FILES as number }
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

test("a restart or fork offers the same tools and hint, also after a failed MCP lookup", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-restart-"))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  t.mock.method(console, "log", () => {})
  const storage = memoryStorage()
  const MCP = ["opencode_list_mcp_events", "opencode_list_mcp_resources", "opencode_read_mcp_resource"]
  const long = "long ".repeat(30)
  const request = (sessionID: string, agent?: string, model = "openai/gpt-6.2-sol") => ({
    sessionID, agent, model, messages: [] as any[], system: [{ type: "text", text: "base" }] as any[],
    tools: Object.fromEntries(["shell", "opencode_models", ...MCP].map((name) => [name, { description: long }])) as Record<string, any>,
  })
  const start = async (list: () => Promise<any>) => {
    const plugin = await loadPlugin({ cwd: dir, storage, mcpList: list, permissionAssert: async () => "allow", parentOf: { child: "flaky" } })
    t.after(plugin.cleanup)
    return plugin.hooks
  }
  const send = async (hooks: any, ...args: Parameters<typeof request>) => {
    const event = request(...args)
    await hooks["session.context"](event)
    return { tools: Object.keys(event.tools), description: event.tools.opencode_models.description, system: event.system }
  }

  const first = await start(async () => { throw new Error("not ready") })
  const flaky = await send(first, "flaky", "lead")
  assert.ok(MCP.every((name) => flaky.tools.includes(name)), "an unknown server list keeps the tools")
  assert.equal(flaky.description, "Load first. List available models and variants.", "short for every model")
  assert.equal(storage.rows.get("surface/v1/flaky").mcpless, false)
  await first["tool.execute.before"]({ sessionID: "flaky", agent: "lead", tool: "shell", callID: "l", input: { command: "bin/agent tools load opencode_models" } })
  assert.deepEqual(storage.rows.get("surface/v1/flaky").selected, ["lead:opencode_models"])

  // The same session after a restart, where the server list now answers "none".
  const second = await start(async () => ({ data: [] }))
  assert.deepEqual(await send(second, "flaky", "lead"), flaky)
  const use = (sessionID: string, agent = "lead") => second["tool.execute.before"]({ sessionID, agent, tool: "opencode_models", callID: "u", input: {} })
  await use("flaky")
  // A tool loaded by one role stays unloaded for another.
  await send(second, "flaky", "worker")
  await assert.rejects(async () => use("flaky", "worker"), /load it first/)

  await second["session.fork"]({ sessionID: "child" })
  assert.deepEqual(await send(second, "child", "lead"), flaky)
  await use("child")

  // A new session decides by itself, and keeps that when a server appears later.
  const none = await send(second, "none", "lead")
  assert.deepEqual(none.tools, ["shell", "opencode_models"])
  const third = await start(async () => ({ data: [{ name: "added" }] }))
  assert.deepEqual(await send(third, "none", "lead"), none)

  // A summary right after a restart names no agent, and may offer no tools at all.
  const summary: any = { sessionID: "none", messages: [], system: [{ type: "text", text: "base" }] }
  await third["session.compaction"](summary)
  assert.deepEqual(summary.system, none.system)
})

test("a request without tools still loses the host skills and gets the hint", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-toolless-"))
  t.mock.method(console, "log", () => {})
  const { hooks, cleanup } = await loadPlugin({ cwd: dir, permissionAssert: async () => "allow" })
  t.after(() => {
    cleanup()
    rmSync(dir, { recursive: true, force: true })
  })
  const source = readFileSync(path.join(COMPACT_DIR, "host-skills.test.ts"), "utf8")
  const skills = JSON.parse(/const HOST = (".*")\n/.exec(source)![1]!) as string
  const system = () => [{ type: "text", text: `${skills}\n\nRules` }]
  const withTools: any = { sessionID: "w", agent: "worker", system: system(), messages: [],
    tools: { shell: { description: "s" }, skill: { description: "k" }, opencode_models: { description: "m" } } }
  await hooks["session.context"](withTools)
  assert.deepEqual(Object.keys(withTools.tools), ["shell", "opencode_models"])
  for (const tools of [undefined, Object.freeze({ shell: { description: "s" } })]) {
    const event: any = { sessionID: "w", agent: "worker", system: system(), messages: [], tools }
    await hooks["session.context"](event)
    assert.deepEqual(event.system, withTools.system)
  }
  const lead: any = { sessionID: "l", agent: "lead", system: system(), messages: [] }
  await hooks["session.context"](lead)
  assert.deepEqual(lead.system, system())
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

test("cacheLifetime falls back to the OpenAI retention setting", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-retention-"))
  t.mock.method(console, "log", () => {})
  const { emit, cleanup } = await loadPlugin({
    cwd: dir,
    modelList: async () => ({ data: [
      { providerID: "openai", id: "a", settings: { prompt_cache_retention: "24h" } },
      { providerID: "openai", id: "b", settings: { cache: { ttl: "5m" }, prompt_cache_retention: "24h" } },
      { providerID: "openai", id: "c", settings: { prompt_cache_retention: "in_memory" } },
    ] }),
  })
  t.after(() => {
    cleanup()
    rmSync(dir, { recursive: true, force: true })
  })
  for (const id of ["a", "b", "c"])
    await emit({ type: "session.step.ended", data: { sessionID: id, assistantMessageID: id, model: { providerID: "openai", id },
      tokens: { input: 1, output: 1, cache: { read: 0, write: 0 } } } })
  let rows: any[] = []
  for (let i = 0; i < 80 && rows.length < 3; i++) {
    try {
      rows = readFileSync(path.join(dir, "target", "agent-metrics", "steps.jsonl"), "utf8").trim().split("\n").map((line) => JSON.parse(line))
    } catch { /* Not written yet: look again. */ }
    await new Promise((r) => setTimeout(r, 25))
  }
  assert.deepEqual(Object.fromEntries(rows.map((row) => [row.sessionID, row.cacheTtl])), { a: 86400, b: 300, c: undefined })
})

test("multi-file cover keeps 32 files, survives edits, invalidates deleted paths, and stops diff streak at 4", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-cover-"))
  t.mock.method(console, "log", () => {})
  const { hooks, cleanup, maxCoverFiles } = await loadPlugin({ cwd: dir })
  t.after(() => {
    cleanup()
    rmSync(dir, { recursive: true, force: true })
  })

  assert.equal(maxCoverFiles, 32)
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

  const files = Array.from({ length: maxCoverFiles + 1 }, (_, i) => ({ name: `src/f${i}.ts`, lines: makeLines(`f${i}`) }))
  for (let i = 0; i < files.length; i++) {
    await readFile(`r${i}`, files[i]!.name, files[i]!.lines, 70)
    await hooks["session.context"]({ sessionID: "s-cov", agent: "worker", messages })
  }

  // file1 (still visible) interior sub-range collapses; file0 (evicted) stays full.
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
    await hooks["tool.execute.after"]({
      sessionID: "s-cov", tool: ["patch", "apply_patch", "edit", "write", "patch"][s-1],
      callID: `edit${s}`, status: "completed",
      input: s === 3 || s === 4 ? { path: "src/f3.ts" } :
        { patchText: `*** Begin Patch\n*** ${s === 2 ? "Add" : "Update"} File: src/f3.ts\n*** End Patch` },
      result: { content: [{ type: "text", text: "ok" }] },
    })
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

test("four disjoint pages survive parallel appends and policy duplicates expire with the harness", async t => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-pages-"))
  t.after(() => rmSync(dir, {recursive:true, force:true}))
  const git = path.join(dir, ".agent-harness", ".git")
  mkdirSync(git, {recursive:true})
  const head = path.join(git, "HEAD")
  writeFileSync(head, "a".repeat(40) + "\n")
  t.mock.method(console, "warn", () => {})
  const {hooks, cleanup} = await loadPlugin({cwd:dir})
  t.after(cleanup)
  const sessionID = "pages"
  const messages: unknown[] = []
  const context = () => hooks["session.context"]({sessionID, messages})
  const read = async (id:string, start:number, count:number, limit=count, file="example") => {
    const text = makeRead(file,start,Array.from({length:count},(_,i)=>"warning content ".repeat(3)+(i+start)))
    const event = {tool:"read", input:{path:file,offset:start,limit}, callID:id, sessionID, status:"completed",
      result:{content:[{type:"text",text}],metadata:{truncated:false}}}
    await hooks["tool.execute.after"](event)
    const value = event.result.content[0]!.text
    messages.push({role:"tool",content:[{id,name:"read",result:{type:"text",value}}]})
    return value
  }
  await context()
  await Promise.all([1,31,61,91,121].map(start => read(String(start),start,30)))
  await read("policy",1,30,30,"docs/agents/a.md")
  await context()
  const combined = await read("overlap",1,160)
  assert.equal(combined.match(/see latest retained/g)?.length,4)
  assert.ok(combined.includes("2: warning"))
  assert.match(await read("again",1,30,500,"docs/agents/a.md"), /^\[unchanged/)
  writeFileSync(head, "b".repeat(40) + "\n")
  await context()
  assert.match(await read("updated",1,30,30,"docs/agents/a.md"), /^Read file/)
  assert.match(await read("ordinary",31,30,999), /^\[unchanged/)
})

async function deliverySession(t: import("node:test").TestContext) {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-delivery-"))
  t.after(() => rmSync(dir, {recursive:true, force:true}))
  t.mock.method(console, "log", () => {})
  const {hooks, cleanup} = await loadPlugin({cwd:dir})
  t.after(cleanup)
  const messages: {role:string; content:{id:string; name:string; result:{type:string; value:string}}[]}[] = []
  const context = (sessionID="delivery") => hooks["session.context"]({sessionID, messages})
  let next = 0
  const send = async (tool:string, input:Record<string,unknown>, text:string, exit=0, sessionID="delivery") => {
    const id = String(++next)
    const event = {tool, input, callID:id, sessionID, status:"completed",
      result:{content:[{type:"text",text}],metadata:{truncated:false,exit}}}
    await hooks["tool.execute.after"](event)
    const value = event.result.content[0]!.text
    messages.push({role:"tool",content:[{id,name:tool,result:{type:"text",value}}]})
    return value
  }
  return {dir, messages, context, send}
}

test("bare and headed agent reads share verified rows with native reads in the correct workdir", async t => {
  const {context,send} = await deliverySession(t)
  const lines = Array.from({length:60}, (_,i) => "sample ".repeat(6) + i)
  const native = makeRead("src/file",1,lines)
  const bare = native.split("\n").slice(1).join("\n") + "\n"
  const sub = bare.split("\n").slice(5,45).join("\n")
  await send("read",{path:"src/file"},native)
  await context()
  const shell = (command:string,text:string,workdir="src",exit=0) => send("shell",{command,workdir},text,exit)
  assert.match(await shell("bin/agent read ./file 1-60",bare), /^\[unchanged/)
  assert.match(await shell("bin/agent read file 6-45",sub), /lines 7-44: see latest retained read/)
  assert.match(await shell("bin/agent read file:6-45","@ file\n"+sub+"\nextra"), /see latest retained read.*\n45: .*\nextra$/)
  assert.equal(await shell("bin/agent read file 6-45",sub,"other"),sub)
  assert.equal(await shell("bin/agent read file 6-45",sub,"src",1),sub)
  for (const command of ["bin/agent read --as=cat file","bin/agent read file 6-45; echo","bin/agent read file 6-46"])
    assert.equal(await shell(command,sub),sub)
  const changed = sub.replace("20: ","20:  ")
  assert.equal(await shell("bin/agent read file 6-45",changed),changed)
  const mixed = "@ file\n" + sub + "\n@ other\n1: anything"
  assert.equal(await shell("bin/agent read file 6-45",mixed),mixed)
  await shell("bin/agent read other 1-60","@ other\n"+bare)
  await context()
  assert.match(await shell("bin/agent read other 6-45",sub), /see latest retained/)
  assert.match(await send("read",{path:"src/other",offset:6},makeRead("src/other",6,lines.slice(5,45))), /see latest retained/)
})

test("only complete, successful, visible lookups in the same session deduplicate", async t => {
  const {send,context,messages} = await deliverySession(t)
  for (const command of ["git status -s","git diff --stat","git show HEAD","bin/agent find 'term' src",
    "bin/agent outline a","bin/agent symbol f","bin/agent section f","bin/agent crates",""]) {
    const tool = command ? "shell" : "webfetch"
    const raw = command + "é".repeat(101)
    const run = (text=raw,exit=0,session="delivery") => send(tool,{command},text,exit,session)
    assert.equal(await run(),raw)
    await context()
    assert.match(await run(),/^\[unchanged;/)
    assert.equal(await run(raw,1),raw)
    assert.equal(await run(raw,0,"other"),raw)
    assert.equal(await run(raw+"!"),raw+"!")
    messages[0]!.content[0]!.result.value += " changed"
    await context()
    assert.equal(await run(),raw)
    messages.length = 0
    await context()
  }
  for (const command of ["git status | wc","git diff >log","git show && echo","git add x","bin/agent log read id"]) {
    const raw = "x".repeat(201)
    await send("shell",{command},raw)
    await context()
    assert.equal(await send("shell",{command},raw),raw)
  }
})

test("long Markdown points to the exact full archive, with up to 60 numbered headings", async t => {
  const {dir,send} = await deliverySession(t)
  const markdown = Array.from({length:61},(_,i) => `## Head ${i}\n${"é".repeat(150)}\n`).join("")
  const toc = await send("webfetch",{},markdown)
  const archive = readFileSync(path.join(dir,"target","agent-records","delivery.jsonl"),"utf8")
  const receipt = createHash("sha256").update(archive).digest("hex").slice(0,32)
  assert.equal(JSON.parse(archive).output,markdown)
  assert.equal(toc.split("\n")[0],`[markdown 122 lines, ${Buffer.byteLength(markdown)} bytes; full: bin/agent log read ${receipt} --kind record; search: bin/agent log find QUERY ${receipt} --kind record]`)
  assert.equal(toc.split("\n").length,61)
  assert.ok(toc.endsWith("119: ## Head 59"))
  for (const raw of ["# x\n".repeat(5).padEnd(8000), "# x\n".repeat(4).padEnd(8001), ("# "+"x".repeat(1500)+"\n").repeat(6)])
    assert.equal(await send("webfetch",{},raw), raw)
})

test("restoring a large cut diff archives every context row before delivering -U1", async t => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-diff-"))
  t.after(() => rmSync(dir, {recursive:true, force:true}))
  const {hooks,cleanup} = await loadPlugin({cwd:dir})
  t.after(cleanup)
  const file = path.join(dir,"diff")
  const context = " " + "x".repeat(4000) + "\n"
  const raw = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,7 +1,7 @@\n"+context.repeat(3)+"-before\n+after\n"+context.repeat(3)
  writeFileSync(file,raw)
  const event = {sessionID:"diff",callID:"restore",tool:"shell",input:{command:"git diff"},status:"completed",
    result:{content:[{type:"text",text:"cut"}],metadata:{exit:0,truncated:true},output:{fullOutputPath:file,output:"cut"}}}
  await hooks["tool.execute.after"](event)
  const archive = readFileSync(path.join(dir,"target","agent-records","diff.jsonl"),"utf8")
  const receipt = createHash("sha256").update(archive).digest("hex").slice(0,32)
  assert.equal(JSON.parse(archive).output,raw)
  const shown = event.result.content[0]!.text
  assert.ok(shown.endsWith(`[diff context trimmed to -U1; full: bin/agent log read ${receipt} --kind record]`))
  assert.equal(event.result.output.output,shown)
  assert.equal(event.result.metadata.truncated,false)
})

test("edit and write shorten only the reviewed OpenCode descriptions, preserving schemas and custom prose", async t => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-prose-"))
  t.after(() => rmSync(dir, {recursive:true, force:true}))
  const {hooks,cleanup} = await loadPlugin({cwd:dir})
  t.after(cleanup)
  const edit = "Edit the contents of a file by finding and replacing exact text. When editing text from Read output, preserve the exact indentation (tabs or spaces) and omit the line-number prefix, such as `1: `. Never include the prefix in oldString or newString. Write line breaks as \\n; the file's existing CRLF or LF line endings are matched and preserved. To change line endings themselves, make oldString and newString differ only in \\r; that edit applies to the exact bytes. If there is no exact match, the edit retries while ignoring typographic quote, dash, and space variants, then trailing whitespace on each line. The edit fails if oldString is not found. By default, oldString must identify a UNIQUE location. Multiple matches FAIL unless replaceAll is true. Add more surrounding context to disambiguate, or set replaceAll to true to replace every occurrence. Use replaceAll when the change should apply to every occurrence, such as renaming a variable."
  const write = "Writes a file to the local filesystem, overwriting if one exists.\n\nMissing parent directories are created automatically.\n\nUse this tool to create new files or overwrite existing files. For partial changes, use the edit tool instead."
  const schema = {type:"object"}
  for (const hook of ["session.context","session.generate","session.compaction"]) {
    const tools = {edit:{description:edit, schema}, write:{description:write, schema}}
    await hooks[hook]!({sessionID:"prose",agent:"worker",tools,messages:[]})
    for (const word of ["exact text","indentation","1: ","\\n","CRLF/LF","\\r","oldString","unique","replaceAll: true"])
      assert.ok(tools.edit.description.includes(word),word)
    assert.match(tools.write.description,/overwrite a local file.*parent directories.*automatically.*edit for partial changes/)
    assert.ok(tools.edit.description.length < edit.length && tools.write.description.length < write.length)
    assert.equal(tools.edit.schema,schema)
    assert.equal(tools.write.schema,schema)
    const custom = {edit:{description:edit+" "},write:{description:write+" "}}
    await hooks[hook]!({sessionID:"prose",agent:"worker",tools:custom,messages:[]})
    assert.deepEqual(custom,{edit:{description:edit+" "},write:{description:write+" "}})
  }
})

test("execute.before throws synchronously without storage or with cached surface, and loads storage after restart", async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), "idx-sync-before-"))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  t.mock.method(console, "log", () => {})

  const nostore = await loadPlugin({ cwd: dir })
  t.after(nostore.cleanup)
  assert.throws(
    () => nostore.hooks["tool.execute.before"]!({ sessionID: "s1", agent: "worker", tool: "shell", input: { command: "true && grep -rn word / | wc" } }),
    /bin\/agent find/,
  )

  const storage = memoryStorage()
  const first = await loadPlugin({ cwd: dir, storage, mcpList: async () => ({ data: [{ name: "m" }] }), permissionAssert: async () => "allow" })
  t.after(first.cleanup)
  await first.hooks["session.context"]!({
    sessionID: "cached",
    agent: "runner",
    model: "openai/gpt-6.2-sol",
    messages: [],
    system: [{ type: "text", text: "base" }],
    tools: { shell: { description: "s" }, opencode_models: { description: "m" } },
  })
  assert.throws(
    () => first.hooks["tool.execute.before"]!({ sessionID: "cached", agent: "runner", tool: "shell", input: { command: "true && grep -rn word / | wc" } }),
    /bin\/agent find/,
  )
  await first.hooks["tool.execute.before"]!({
    sessionID: "cached",
    agent: "runner",
    tool: "shell",
    callID: "load-1",
    input: { command: "bin/agent tools load opencode_models" },
  })

  // Fresh restart: calling execute.before before session.context still loads persisted runner role.
  const seenPermissions: any[] = []
  const second = await loadPlugin({
    cwd: dir,
    storage,
    mcpList: async () => ({ data: [{ name: "m" }] }),
    permissionAssert: async (req) => {
      seenPermissions.push(req)
      return "allow"
    },
  })
  t.after(second.cleanup)
  const input = { command: "cargo test --lib" }
  await second.hooks["tool.execute.before"]!({
    sessionID: "cached",
    tool: "shell",
    input,
  })
  assert.equal(input.command, "AGENT_ROLE=runner bin/agent run --format cargo-test -- cargo test --lib")
  assert.equal(seenPermissions.length, 1)
  assert.equal(seenPermissions[0].agent, "runner")
  assert.deepEqual(seenPermissions[0].resources, ["cargo test --lib"])
  assert.equal(storage.rows.get("surface/v1/cached").role, "runner")
  assert.deepEqual(storage.rows.get("surface/v1/cached").selected, ["runner:opencode_models"])
})
