import { anchorNotices, setBounded, type Notice, type Notices } from "./logic.ts"

// The host's per-plugin key-value store. Older hosts have none.
type Storage = {
  get(key: string): Promise<unknown>
  set(key: string, value: any): Promise<void>
  remove(key: string): Promise<void>
  scan(options: { prefix: string; after?: string }): Promise<{ entries: readonly { key: string; value: unknown }[]; next?: string }>
}

const DAY = 24 * 60 * 60 * 1000
const KEEP = 30 * DAY
const RETRY_COOLDOWN_MS = 60_000

/** How a kind of value is kept: its keys, its stored form, and how to read that form back. */
type Format<Value> = {
  prefix: string
  /** What a failing store costs, for the log. */
  loses: string
  empty: Value
  isEmpty(value: Value): boolean
  write(value: Value): object
  read(row: Record<string, unknown>): Value | undefined
}

// One value per session, kept across restarts and eviction.
class SessionStore<Value> {
  private readonly sessions = new Map<string, Value>()
  private readonly writes = new Map<string, Promise<void>>()
  private readonly copies = new Map<string, Promise<void>>()
  private readonly reads = new Map<string, Set<{ stale: boolean }>>()
  private failedAt = 0
  private readonly format: Format<Value>
  private readonly storage?: Storage
  private readonly retryCooldownMs: number
  private readonly now: () => number

  constructor(format: Format<Value>, storage?: Storage, retryCooldownMs = RETRY_COOLDOWN_MS, now: () => number = Date.now) {
    this.format = format
    this.storage = storage
    this.retryCooldownMs = retryCooldownMs
    this.now = now
  }

  // A broken store costs at most the durability, never the request.
  private async attempt<T>(work: (storage: Storage) => Promise<T>): Promise<T | undefined> {
    if (!this.storage) return
    if (this.failedAt && this.now() - this.failedAt < this.retryCooldownMs) return
    try {
      const value = await work(this.storage)
      this.failedAt = 0
      return value
    } catch (error) {
      if (!this.failedAt) console.error(`[agent-compact] ${this.format.loses}`, error)
      this.failedAt = this.now()
    }
  }

  private parse(value: unknown): { ts: number; value: Value } | undefined {
    if (!value || typeof value !== "object") return
    const row = value as Record<string, unknown>
    const parsed = typeof row.ts === "number" ? this.format.read(row) : undefined
    return parsed === undefined ? undefined : { ts: row.ts as number, value: parsed }
  }

  private invalidateReads(sessionID: string): void {
    const active = this.reads.get(sessionID)
    if (!active) return
    for (const marker of active) marker.stale = true
  }

  protected async save(sessionID: string, value: Value): Promise<void> {
    this.invalidateReads(sessionID)
    setBounded(this.sessions, sessionID, value)
    // One write at a time per session, or a slow older one could land last.
    const write = (this.writes.get(sessionID) ?? Promise.resolve()).then(async () => {
      await this.attempt((storage) => this.format.isEmpty(value)
        ? storage.remove(this.format.prefix + sessionID)
        : storage.set(this.format.prefix + sessionID, { ts: Date.now(), ...this.format.write(value) }))
    })
    this.writes.set(sessionID, write)
    await write
    if (this.writes.get(sessionID) === write) this.writes.delete(sessionID)
  }

  async load(sessionID: string): Promise<Value> {
    for (;;) {
      while (this.copies.has(sessionID)) await this.copies.get(sessionID)
      const known = this.recall(sessionID)
      if (known !== undefined) return known
      // An evicted session may still be writing its newest value; re-check copies before returning cache.
      if (this.writes.has(sessionID)) {
        await this.writes.get(sessionID)
        continue
      }
      const marker = { stale: false }
      let active = this.reads.get(sessionID)
      if (!active) {
        active = new Set()
        this.reads.set(sessionID, active)
      }
      active.add(marker)
      let row: { ts: number; value: Value } | undefined
      try {
        row = this.parse(await this.attempt((storage) => storage.get(this.format.prefix + sessionID)))
        // Another call or fork copy may have loaded and changed it meanwhile.
        while (this.copies.has(sessionID) || this.writes.has(sessionID)) {
          await (this.copies.get(sessionID) ?? this.writes.get(sessionID))
        }
      } finally {
        active.delete(marker)
        if (active.size === 0 && this.reads.get(sessionID) === active) this.reads.delete(sessionID)
      }
      const newer = this.recall(sessionID)
      if (newer !== undefined) return newer
      if (marker.stale) continue
      const value = row?.value ?? this.format.empty
      if (row && Date.now() - row.ts > DAY) await this.save(sessionID, value)
      else setBounded(this.sessions, sessionID, value)
      return value
    }
  }

  /** What memory holds, without asking the store. */
  protected recall(sessionID: string): Value | undefined {
    const known = this.sessions.get(sessionID)
    // Evict by last use, not by first value.
    if (known !== undefined) setBounded(this.sessions, sessionID, known)
    return known
  }

  /** What memory holds without waiting on storage, or empty when no storage exists. */
  peek(sessionID: string): Value | undefined {
    if (this.copies.has(sessionID)) return
    const known = this.recall(sessionID)
    if (known !== undefined) return known
    if (!this.storage) return this.format.empty
  }

  async copy(from: string, to: string): Promise<void> {
    if (from === to) return
    const prev = this.copies.get(to) ?? Promise.resolve()
    const task = prev.then(async () => {
      const value = await this.load(from)
      if (!this.format.isEmpty(value)) await this.save(to, value)
    })
    const tracked: Promise<void> = task.catch(() => {}).finally(() => {
      if (this.copies.get(to) === tracked) this.copies.delete(to)
    })
    this.copies.set(to, tracked)
    this.invalidateReads(to)
    await task
  }

  async expire(now = Date.now()): Promise<void> {
    await this.attempt(async (storage) => {
      let after: string | undefined
      const seen = new Set<string>()
      for (let pages = 0; pages < 1000; pages++) {
        const page = await storage.scan({ prefix: this.format.prefix, after })
        for (const { key, value } of page.entries) {
          const row = this.parse(value)
          if (!row || now - row.ts > KEEP) await storage.remove(key)
        }
        if (page.next === undefined || seen.has(page.next)) break
        seen.add(page.next)
        after = page.next
      }
    })
  }
}

const NOTICES: Format<Notices> = {
  prefix: "notices/v1/",
  loses: "notice storage failed; notices will not survive a restart",
  empty: new Map(),
  isEmpty: (notices) => notices.size === 0,
  write: (notices) => ({ notices: [...notices] }),
  read: ({ notices }) => Array.isArray(notices) && notices.every((entry) =>
    Array.isArray(entry) && Number.isSafeInteger(entry[0]) &&
    typeof entry[1]?.hash === "string" && Array.isArray(entry[1].texts) &&
    entry[1].texts.every((text: unknown) => typeof text === "string"))
    ? new Map(notices as [number, Notice][]) : undefined,
}

// Notices are part of the history a provider has cached. Keep them across
// restarts and eviction so the next request repeats them at the same position.
export class NoticeStore extends SessionStore<Notices> {
  constructor(storage?: Storage, retryCooldownMs?: number, now?: () => number) {
    super(NOTICES, storage, retryCooldownMs, now)
  }

  async add(sessionID: string, messages: readonly any[], texts: string[]): Promise<Notices> {
    const before = await this.load(sessionID)
    if (!before.size && !texts.length) return before
    const after = anchorNotices(messages, before, texts)
    if (after.size !== before.size || [...after].some(([index, notice]) => before.get(index) !== notice))
      await this.save(sessionID, after)
    return after
  }
}

/** What shaped the tools and system prompt that a session's provider has cached. */
export type Surface = {
  readonly role?: string
  /** The session began with no MCP server configured. Decided once. */
  readonly mcpless?: boolean
  /** Roles that were offered the optional tools. */
  readonly offeredOptional?: readonly string[]
  /** Optional tools that were loaded, as "role:tool". */
  readonly selected?: readonly string[]
}

const isTexts = (value: unknown): boolean => value === undefined || Array.isArray(value) && value.every((text) => typeof text === "string")

const SURFACE: Format<Surface> = {
  prefix: "surface/v1/",
  loses: "surface storage failed; a restart may change the tools a session is offered",
  empty: {},
  isEmpty: (surface) => Object.keys(surface).length === 0,
  write: (surface) => surface,
  read: ({ ts: _, ...row }) =>
    (row.role === undefined || typeof row.role === "string") && (row.mcpless === undefined || typeof row.mcpless === "boolean") &&
    isTexts(row.offeredOptional) && isTexts(row.selected) ? row as Surface : undefined,
}

// Tools and system lead the cached prefix. A restart that shaped them differently
// would send the whole history again at full price.
export class SurfaceStore extends SessionStore<Surface> {
  constructor(storage?: Storage, retryCooldownMs?: number, now?: () => number) {
    super(SURFACE, storage, retryCooldownMs, now)
  }

  /** Changes the newest value. Unchanged fields cost no write. */
  async update(sessionID: string, change: (surface: Surface) => Surface): Promise<Surface> {
    const loaded = await this.load(sessionID)
    const before = this.recall(sessionID) ?? loaded
    const after = { ...before, ...change(before) }
    if (JSON.stringify(after) !== JSON.stringify(before)) await this.save(sessionID, after)
    return after
  }
}
