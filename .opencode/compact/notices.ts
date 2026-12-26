import { anchorNotices, setBounded, type Notice, type Notices } from "./logic.ts"

// The host's per-plugin key-value store. Older hosts have none.
type Storage = {
  get(key: string): Promise<unknown>
  set(key: string, value: any): Promise<void>
  remove(key: string): Promise<void>
  scan(options: { prefix: string; after?: string }): Promise<{ entries: readonly { key: string; value: unknown }[]; next?: string }>
}
type Row = { ts: number; notices: [number, Notice][] }

const PREFIX = "notices/v1/"
const DAY = 24 * 60 * 60 * 1000
const KEEP = 30 * DAY

const parse = (value: unknown): Row | undefined => {
  const row = value as Row | undefined
  if (typeof row?.ts !== "number" || !Array.isArray(row.notices)) return
  return row.notices.every((entry) => Array.isArray(entry) && Number.isSafeInteger(entry[0]) &&
    typeof entry[1]?.hash === "string" && Array.isArray(entry[1].texts) &&
    entry[1].texts.every((text) => typeof text === "string")) ? row : undefined
}

const RETRY_COOLDOWN_MS = 60_000

// Notices are part of the history a provider has cached. Keep them across
// restarts and eviction so the next request repeats them at the same position.
export class NoticeStore {
  private readonly sessions = new Map<string, Notices>()
  private failedAt = 0
  private readonly storage?: Storage
  private readonly retryCooldownMs: number
  private readonly now: () => number

  constructor(storage?: Storage, retryCooldownMs = RETRY_COOLDOWN_MS, now: () => number = Date.now) {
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
      if (!this.failedAt) console.error("[agent-compact] notice storage failed; notices will not survive a restart", error)
      this.failedAt = this.now()
    }
  }

  private async save(sessionID: string, notices: Notices): Promise<void> {
    setBounded(this.sessions, sessionID, notices)
    await this.attempt((storage) => notices.size
      ? storage.set(PREFIX + sessionID, { ts: Date.now(), notices: [...notices] })
      : storage.remove(PREFIX + sessionID))
  }

  async load(sessionID: string): Promise<Notices> {
    const known = this.sessions.get(sessionID)
    if (known) {
      // Evict by last use, not by first notice.
      setBounded(this.sessions, sessionID, known)
      return known
    }
    const row = parse(await this.attempt((storage) => storage.get(PREFIX + sessionID)))
    const notices: Notices = new Map(row?.notices)
    if (row && Date.now() - row.ts > DAY) await this.save(sessionID, notices)
    else setBounded(this.sessions, sessionID, notices)
    return notices
  }

  async add(sessionID: string, messages: readonly any[], texts: string[]): Promise<Notices> {
    const before = await this.load(sessionID)
    if (!before.size && !texts.length) return before
    const after = anchorNotices(messages, before, texts)
    if (after.size !== before.size || [...after].some(([index, notice]) => before.get(index) !== notice))
      await this.save(sessionID, after)
    return after
  }

  async copy(from: string, to: string): Promise<void> {
    const notices = await this.load(from)
    if (notices.size) await this.save(to, notices)
  }

  async expire(now = Date.now()): Promise<void> {
    await this.attempt(async (storage) => {
      let after: string | undefined
      const seen = new Set<string>()
      for (let pages = 0; pages < 1000; pages++) {
        const page = await storage.scan({ prefix: PREFIX, after })
        for (const { key, value } of page.entries) {
          const row = parse(value)
          if (!row || now - row.ts > KEEP) await storage.remove(key)
        }
        if (page.next === undefined || seen.has(page.next)) break
        seen.add(page.next)
        after = page.next
      }
    })
  }
}
