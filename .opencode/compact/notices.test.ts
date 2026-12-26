import assert from "node:assert/strict"
import { test } from "node:test"
import { MAX_SESSION_ENTRIES, noticeHash, placeNotices } from "./logic.ts"
import { NoticeStore, SurfaceStore } from "./notices.ts"

const memory = () => {
  const rows = new Map<string, any>()
  return {
    rows,
    get: async (key: string) => rows.get(key),
    set: async (key: string, value: any) => void rows.set(key, JSON.parse(JSON.stringify(value))),
    remove: async (key: string) => void rows.delete(key),
    scan: async ({ prefix, after }: { prefix: string; after?: string }) => {
      const keys = [...rows.keys()].filter((key) => key.startsWith(prefix) && (!after || key > after)).sort()
      return { entries: keys.slice(0, 1).map((key) => ({ key, value: rows.get(key) })), next: keys.length > 1 ? keys[0] : undefined }
    },
  }
}
const say = (text: string, id = text) => ({ id, role: "user", content: [{ type: "text", text }] })

test("a restart or eviction replays every notice at its old position", async () => {
  const storage = memory()
  const first = new NoticeStore(storage)
  const sent = placeNotices([say("a")], await first.add("s", [say("a")], ["stop"]))
  assert.equal(sent.length, 2)
  const history = [say("a"), say("b")]
  const expected = placeNotices(history, await first.add("s", history, []))
  assert.deepEqual(expected.slice(0, 2), sent)
  for (let i = 0; i <= MAX_SESSION_ENTRIES; i++) await first.load(`other-${i}`)
  assert.deepEqual(placeNotices(history, await first.add("s", history, [])), expected)
  assert.deepEqual(placeNotices(history, await new NoticeStore(storage).add("s", history, [])), expected)
})

test("a retry keeps the notice it already sent", async () => {
  const store = new NoticeStore(memory())
  await store.add("s", [say("a")], ["one"])
  assert.deepEqual([...(await store.add("s", [say("a")], ["two"])).values()].map((n) => n.texts), [["one"]])
})

test("replaced history forgets its anchors and frees their positions", async () => {
  const storage = memory()
  const store = new NoticeStore(storage)
  await store.add("s", [say("a")], ["old"])
  const after = await store.add("s", [say("summary")], ["new"])
  assert.deepEqual([...after], [[0, { hash: noticeHash(say("summary")), texts: ["new"] }]])
  await store.add("s", [say("other")], [])
  assert.equal(storage.rows.size, 0)
})

test("a fork repeats its parent's notices under new message IDs", async () => {
  const storage = memory()
  await new NoticeStore(storage).add("parent", [say("a")], ["stop"])
  const store = new NoticeStore(storage)
  await store.copy("parent", "child")
  assert.equal(placeNotices([say("a", "new-id")], await store.load("child")).length, 2)
})

test("missing, corrupt or failing storage never blocks a request", async (t) => {
  const logged = t.mock.method(console, "error", () => {})
  const fail = async () => { throw new Error("disk") }
  const broken = { get: fail, set: fail, remove: fail, scan: fail }
  for (const storage of [undefined, broken]) {
    const store = new NoticeStore(storage as any)
    await store.expire()
    assert.equal((await store.add("s", [say("a")], ["stop"])).size, 1)
    assert.equal((await store.add("s", [say("a"), say("b")], [])).size, 1)
  }
  assert.equal(logged.mock.callCount(), 1)
  const storage = memory()
  storage.rows.set("notices/v1/s", { ts: 1, notices: [[0, { hash: 3 }]] })
  assert.equal((await new NoticeStore(storage).load("s")).size, 0)
})

test("only entries unused for 30 days expire", async () => {
  const storage = memory()
  const day = 86_400_000
  for (const [key, age] of [["a", 31], ["b", 2], ["c", 40]] as const)
    storage.rows.set(`notices/v1/${key}`, { ts: Date.now() - age * day, notices: [] })
  await new NoticeStore(storage).expire()
  assert.deepEqual([...storage.rows.keys()], ["notices/v1/b"])
  const loaded = await new NoticeStore(storage).load("b")
  assert.equal(loaded.size, 0)
  // Stuck pagination cursor cannot infinite-loop expire().
  let calls = 0
  const stuck = {
    ...memory(),
    scan: async () => { calls++; return { entries: [], next: "same-cursor" } },
  }
  await new NoticeStore(stuck).expire()
  assert.equal(calls, 2)
})

test("retries notice storage after cooldown and resets failure state on recovery", async (t) => {
  t.mock.method(console, "error", () => {})
  let now = 1_000
  let failing = true
  let calls = 0
  const backing = memory()
  const flaky = {
    ...backing,
    get: async (key: string) => {
      calls++
      if (failing) throw new Error("transient")
      return backing.get(key)
    },
    set: async (key: string, value: any) => {
      calls++
      if (failing) throw new Error("transient")
      return backing.set(key, value)
    },
  }
  const store = new NoticeStore(flaky, 60_000, () => now)
  // First call fails and enters 60s cooldown.
  assert.equal((await store.add("s", [say("a")], ["one"])).size, 1)
  const callsAfterFail = calls
  // Within cooldown, storage is skipped.
  now += 30_000
  assert.equal((await store.add("s", [say("a"), say("b")], ["two"])).size, 2)
  assert.equal(calls, callsAfterFail)
  // After cooldown and storage recovery, writes persist again.
  now += 30_001
  failing = false
  assert.equal((await store.add("s", [say("a"), say("b"), say("c")], ["three"])).size, 3)
  assert.ok(calls > callsAfterFail)
  assert.equal(backing.rows.has("notices/v1/s"), true)
})

test("a session's surface survives restart, eviction, fork and concurrent changes", async () => {
  const storage = memory()
  const slow = { ...storage, get: async (key: string) => { await new Promise((done) => setImmediate(done)); return storage.get(key) } }
  const store = new SurfaceStore(slow)
  await Promise.all([
    store.update("s", () => ({ role: "lead" })),
    store.update("s", () => ({ mcpless: true })),
    ...["a", "b"].map((name) => store.update("s", ({ selected = [] }) => ({ selected: [...selected, name] }))),
  ])
  const expected = { role: "lead", mcpless: true, selected: ["a", "b"] }
  assert.deepEqual(await store.load("s"), expected)
  assert.deepEqual(await new SurfaceStore(storage).load("s"), expected)
  for (let i = 0; i <= MAX_SESSION_ENTRIES; i++) await store.load(`other-${i}`)
  assert.deepEqual(await store.load("s"), expected)
  await store.copy("s", "child")
  await store.update("child", () => ({ mcpless: false }))
  assert.deepEqual([(await store.load("s")).mcpless, (await store.load("child")).mcpless], [true, false])
  assert.deepEqual([...storage.rows.keys()].sort(), ["surface/v1/child", "surface/v1/s"])
})

test("an unchanged surface costs no write, and the newest of two writes wins", async () => {
  const storage = memory()
  const releases: (() => void)[] = []
  let writes = 0
  const held = { ...storage, set: async (key: string, value: any) => {
    writes++
    await new Promise<void>((done) => releases.push(done))
    await storage.set(key, value)
  } }
  const store = new SurfaceStore(held)
  const both = [store.update("s", () => ({ role: "a" })), store.update("s", () => ({ role: "b" }))]
  while (writes < 2) {
    await new Promise((done) => setImmediate(done))
    releases.pop()?.()
  }
  while (releases.length) releases.pop()!()
  await Promise.all(both)
  assert.equal(storage.rows.get("surface/v1/s").role, "b")
  await store.update("s", () => ({ role: "b" }))
  assert.equal(writes, 2)
})

test("a missing, broken or corrupt surface store never blocks a request", async (t) => {
  t.mock.method(console, "error", () => {})
  const fail = async () => { throw new Error("disk") }
  for (const storage of [undefined, { get: fail, set: fail, remove: fail, scan: fail }]) {
    const store = new SurfaceStore(storage as any)
    await store.expire()
    await store.update("s", () => ({ mcpless: true }))
    assert.deepEqual(await store.load("s"), { mcpless: true })
  }
  const storage = memory()
  const now = Date.now()
  const rows = { role: { ts: now, role: 1 }, flag: { ts: now, mcpless: "yes" }, list: { ts: now, selected: [1] }, time: { role: "x" }, none: null,
    old: { ts: now - 31 * 86_400_000, role: "x" }, good: { ts: now - 29 * 86_400_000, role: "x" } }
  for (const [key, row] of Object.entries(rows)) storage.rows.set(`surface/v1/${key}`, row)
  storage.rows.set("notices/v1/keep", { ts: 1, notices: [] })
  for (const key of ["role", "flag", "list", "time", "none"]) assert.deepEqual(await new SurfaceStore(storage).load(key), {}, key)
  await new SurfaceStore(storage).expire()
  assert.deepEqual([...storage.rows.keys()], ["surface/v1/good", "notices/v1/keep"])
})

test("peek returns undefined and load waits while copy is pending", async () => {
  // Without storage: copy is still async, so peek forces callers to wait on load.
  const nostore = new SurfaceStore()
  await nostore.update("parent", () => ({ role: "runner" }))
  const noStoreCopy = nostore.copy("parent", "child")
  assert.equal(nostore.peek("child"), undefined)
  assert.deepEqual(await nostore.load("child"), { role: "runner" })
  await noStoreCopy
  assert.deepEqual(nostore.peek("child"), { role: "runner" })

  // With deferred parent load and concurrent copies to the same target.
  const storage = memory()
  storage.rows.set("surface/v1/p1", { ts: Date.now(), role: "lead", mcpless: true })
  storage.rows.set("surface/v1/p2", { ts: Date.now(), role: "runner", mcpless: false })
  const pendingGets = new Map<string, () => void>()
  const deferred = {
    ...storage,
    get: async (key: string) => {
      if (key === "surface/v1/p1" || key === "surface/v1/p2") {
        await new Promise<void>((done) => pendingGets.set(key, done))
      }
      return storage.get(key)
    },
  }
  const store = new SurfaceStore(deferred)
  const firstCopy = store.copy("p1", "child")
  const secondCopy = store.copy("p2", "child")
  assert.equal(store.peek("child"), undefined)
  let settled = false
  const loading = store.load("child").then((surface) => {
    settled = true
    return surface
  })
  await new Promise((done) => setImmediate(done))
  assert.equal(settled, false)
  assert.equal(store.peek("child"), undefined)

  // Release p1 first: secondCopy is still pending so peek stays undefined and load waits.
  pendingGets.get("surface/v1/p1")!()
  await firstCopy
  await new Promise((done) => setImmediate(done))
  assert.equal(settled, false)
  assert.equal(store.peek("child"), undefined)

  // Release p2: load resolves with the newest copied surface and peek is populated.
  pendingGets.get("surface/v1/p2")!()
  assert.deepEqual(await loading, { role: "runner", mcpless: false })
  await secondCopy
  assert.deepEqual(store.peek("child"), { role: "runner", mcpless: false })
})

test("cold load re-reads storage after overlapping copy and cache eviction", async () => {
  // Scenario 1: initial storage.get snapshots empty before copy writes { role: "runner" }, then cache evicts child.
  {
    const storage = memory()
    storage.rows.set("surface/v1/parent", { ts: Date.now(), role: "runner" })
    let releaseFirstGet: (() => void) | undefined
    let firstChildGet = true
    const deferred = {
      ...storage,
      get: async (key: string) => {
        const snapshot = await storage.get(key)
        if (key === "surface/v1/child" && firstChildGet) {
          firstChildGet = false
          await new Promise<void>((done) => { releaseFirstGet = done })
        }
        return snapshot
      },
    }
    const store = new SurfaceStore(deferred)
    const loading = store.load("child")
    while (!releaseFirstGet) await new Promise((done) => setImmediate(done))
    await store.copy("parent", "child")
    for (let i = 0; i <= MAX_SESSION_ENTRIES; i++) await store.load(`evict-empty-${i}`)
    assert.equal(store.peek("child"), undefined)
    releaseFirstGet()
    assert.deepEqual(await loading, { role: "runner" })
    assert.deepEqual(store.peek("child"), { role: "runner" })
  }

  // Scenario 2: initial storage.get snapshots an aged (> DAY) row before copy writes { role: "runner" }, then cache evicts child.
  {
    const day = 86_400_000
    const storage = memory()
    storage.rows.set("surface/v1/parent", { ts: Date.now(), role: "runner" })
    storage.rows.set("surface/v1/child", { ts: Date.now() - 2 * day, role: "lead" })
    let releaseFirstGet: (() => void) | undefined
    let firstChildGet = true
    const deferred = {
      ...storage,
      get: async (key: string) => {
        const snapshot = await storage.get(key)
        if (key === "surface/v1/child" && firstChildGet) {
          firstChildGet = false
          await new Promise<void>((done) => { releaseFirstGet = done })
        }
        return snapshot
      },
    }
    const store = new SurfaceStore(deferred)
    const loading = store.load("child")
    while (!releaseFirstGet) await new Promise((done) => setImmediate(done))
    await store.copy("parent", "child")
    for (let i = 0; i <= MAX_SESSION_ENTRIES; i++) await store.load(`evict-aged-${i}`)
    assert.equal(store.peek("child"), undefined)
    releaseFirstGet()
    assert.deepEqual(await loading, { role: "runner" })
    assert.equal(storage.rows.get("surface/v1/child").role, "runner")
  }
})

test("load waiting on writes re-checks pending copies before returning cached value", async () => {
  const storage = memory()
  storage.rows.set("surface/v1/p1", { ts: Date.now(), role: "lead" })
  storage.rows.set("surface/v1/p2", { ts: Date.now(), role: "runner" })
  let releaseInitialWrite: (() => void) | undefined
  let releaseP2: (() => void) | undefined
  let firstChildSet = true
  const deferred = {
    ...storage,
    set: async (key: string, value: any) => {
      if (key === "surface/v1/child" && firstChildSet) {
        firstChildSet = false
        await new Promise<void>((done) => { releaseInitialWrite = done })
      }
      return storage.set(key, value)
    },
    get: async (key: string) => {
      if (key === "surface/v1/p2") {
        await new Promise<void>((done) => { releaseP2 = done })
      }
      return storage.get(key)
    },
  }
  const store = new SurfaceStore(deferred)
  const initialWrite = store.update("child", () => ({ role: "scout" }))
  while (!releaseInitialWrite) await new Promise((done) => setImmediate(done))
  for (let i = 0; i <= MAX_SESSION_ENTRIES; i++) await store.load(`evict-write-${i}`)
  assert.equal(store.peek("child"), undefined)

  let settled = false
  const loading = store.load("child").then((surface) => {
    settled = true
    return surface
  })
  await new Promise((done) => setImmediate(done))

  const firstCopy = store.copy("p1", "child")
  const secondCopy = store.copy("p2", "child")
  // Let copy1 load p1 and populate sessions with { role: "lead" } behind the initial write.
  await new Promise((done) => setImmediate(done))
  await new Promise((done) => setImmediate(done))
  releaseInitialWrite()
  await initialWrite
  await firstCopy
  while (!releaseP2) await new Promise((done) => setImmediate(done))
  await new Promise((done) => setImmediate(done))
  assert.equal(settled, false)

  releaseP2()
  assert.deepEqual(await loading, { role: "runner" })
  await secondCopy
  assert.deepEqual(store.peek("child"), { role: "runner" })
})
