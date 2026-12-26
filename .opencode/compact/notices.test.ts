import assert from "node:assert/strict"
import { test } from "node:test"
import { MAX_SESSION_ENTRIES, noticeHash, placeNotices } from "./logic.ts"
import { NoticeStore } from "./notices.ts"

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
