import { createHash } from "node:crypto"
import { closeSync, constants, fstatSync, openSync, readSync } from "node:fs"
import { lstat, mkdir, open, rename, unlink } from "node:fs/promises"
import path from "node:path"
import { hasPartialFlags, isCompleteNumberedRead, setBounded, type ToolAfterEvent, type ToolPart } from "./logic.ts"

type Identity = { id?: unknown; callID?: unknown; toolCallId?: unknown; toolCallID?: unknown; tool_use_id?: unknown }
type RecordRow = {
  ts: string; worktree: string; sessionID: string; tool: string; args: string
  failed: boolean; chars: number; output: string; callID?: string; capture: "partial" | "host"
}
type Receipt = { file: string; offset: number; size: number; id: string; fingerprint: string }

const LOCK_TIMEOUT_MS = 10_000
const LOCK_STALE_MS = 5_000
const LOCK_RETRY_MS = 5
const ARCHIVE_OPEN_FLAGS = constants.O_APPEND | constants.O_CREAT | constants.O_RDWR | constants.O_NOFOLLOW
const LOCK_OPEN_FLAGS = constants.O_CREAT | constants.O_EXCL | constants.O_WRONLY | constants.O_NOFOLLOW

const hash = (data: string | Buffer): string => createHash("sha256").update(data).digest("hex")
const sleep = (ms: number): Promise<void> => new Promise(resolve => setTimeout(resolve, ms))

async function staleLockIno(lockFile: string, staleMs = LOCK_STALE_MS): Promise<number | undefined> {
  let stat
  try {
    stat = await lstat(lockFile)
  } catch {
    // Missing or inaccessible lockfile: caller will retry acquiring directly.
    return undefined
  }
  if (!stat.isFile()) return undefined
  if (Date.now() - stat.mtimeMs > staleMs) return stat.ino
  let fd
  try {
    fd = await open(lockFile, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
    const fstat = await fd.stat()
    if (!fstat.isFile() || fstat.ino !== stat.ino) return undefined
    const buf = Buffer.alloc(64)
    const { bytesRead } = await fd.read(buf, 0, buf.length, 0)
    const pidText = /^(\d+)\b/.exec(buf.subarray(0, bytesRead).toString("utf8"))?.[1]
    if (!pidText) return undefined
    const pid = Number(pidText)
    if (!Number.isSafeInteger(pid) || pid <= 0) return undefined
    try {
      process.kill(pid, 0)
      return undefined
    } catch (err) {
      return (err as NodeJS.ErrnoException).code === "ESRCH" ? stat.ino : undefined
    }
  } catch {
    // Lockfile vanished or unreadable while inspecting: do not reclaim.
    return undefined
  } finally {
    if (fd !== undefined) await fd.close()
  }
}

async function reclaimStaleLock(lockFile: string): Promise<void> {
  const reapFile = `${lockFile}.reap`
  let reapIno: number | undefined
  try {
    const reap = await open(reapFile, LOCK_OPEN_FLAGS, 0o600)
    try {
      reapIno = (await reap.stat()).ino
      await reap.write(`${process.pid}\n`)
    } finally {
      await reap.close()
    }
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code !== "EEXIST") throw err
    // Another contender is reaping; only clear a dead/expired reaper lock.
    const staleReap = await staleLockIno(reapFile, LOCK_STALE_MS * 2)
    if (staleReap !== undefined) {
      try {
        if ((await lstat(reapFile)).ino === staleReap) await unlink(reapFile)
      } catch {
        // Already cleared by another contender.
      }
    }
    return
  }
  try {
    const staleIno = await staleLockIno(lockFile)
    if (staleIno === undefined) return
    const current = await lstat(lockFile).catch(() => undefined)
    if (!current || !current.isFile() || current.ino !== staleIno) return
    const tomb = `${lockFile}.stale-${process.pid}-${Date.now()}-${Math.random().toString(16).slice(2)}`
    try {
      await rename(lockFile, tomb)
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code !== "ENOENT") throw err
      return
    }
    try {
      await unlink(tomb)
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code !== "ENOENT") throw err
    }
  } finally {
    try {
      if (reapIno === undefined || (await lstat(reapFile)).ino === reapIno) {
        await unlink(reapFile)
      }
    } catch {
      // Reaper lock already removed.
    }
  }
}

async function withFileLock<T>(lockFile: string, fn: () => Promise<T>): Promise<T> {
  const deadline = Date.now() + LOCK_TIMEOUT_MS
  let lockIno: number | undefined
  for (;;) {
    try {
      const lock = await open(lockFile, LOCK_OPEN_FLAGS, 0o600)
      try {
        lockIno = (await lock.stat()).ino
        await lock.write(`${process.pid}\n`)
      } finally {
        await lock.close()
      }
      break
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code !== "EEXIST") throw err
      if (Date.now() >= deadline) throw Error("session archive lock timeout; retaining original output")
      if ((await staleLockIno(lockFile)) !== undefined) {
        await reclaimStaleLock(lockFile)
      }
      await sleep(LOCK_RETRY_MS)
    }
  }
  try {
    return await fn()
  } finally {
    try {
      if (lockIno === undefined || (await lstat(lockFile)).ino === lockIno) {
        await unlink(lockFile)
      }
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code !== "ENOENT") throw err
    }
  }
}

export function callID(value: Identity): string | undefined {
  const id = value.callID ?? value.toolCallId ?? value.toolCallID ?? value.tool_use_id ?? value.id
  return typeof id === "string" && id.length ? id : undefined
}

export function captureKind(event: ToolAfterEvent, output: string): RecordRow["capture"] {
  // A read that pages through a long file is truncated, but its page is whole.
  const read = event.tool === undefined || event.tool === "read"
  const wholePage = read && isCompleteNumberedRead(output)
  if (read && hasPartialFlags(event)) return "partial"
  const structured = event.result as {output?:unknown} | undefined
  let explicitComplete = wholePage
  const isPartial = (flags: Record<string, unknown>, page = false): boolean =>
    flags.truncated === true && !page || flags.partial === true || flags.complete === false || typeof flags.outputPath === "string"
  for (const value of [event,event.result,structured?.output,event.output,event.error]) {
    if (!value || typeof value !== "object") continue
    const flags = value as Record<string, unknown>
    if (isPartial(flags)) return "partial"
    if (flags.truncated === false) explicitComplete = true
    if (flags.metadata && typeof flags.metadata === "object") {
      const metadata = flags.metadata as Record<string, unknown>
      if (isPartial(metadata,wholePage)) return "partial"
      if (metadata.truncated === false) explicitComplete = true
    }
  }
  if (explicitComplete) return "host"
  // PERF: COMP1 — prefilter before line-anchored truncation regex to avoid per-line backtracking on large outputs.
  if (!/truncated|output saved to/i.test(output)) return "host"
  return /(?:^|\n)(?:\[[^\n]*truncated\b|[^\n]*output truncated\b|[^\n]*truncated (?:to|at|after) \d+|[^\n]*output saved to\b)/i.test(output) ? "partial" : "host"
}

export class Archive {
  private readonly receipts = new Map<string, Receipt>()
  private readonly writes = new Map<string,Promise<void>>()

  async append(file: string, row: RecordRow): Promise<string | undefined> {
    // Parallel tool results must not all choose the same pre-append offset.
    const previous = this.writes.get(file) ?? Promise.resolve()
    let done!: () => void
    const current = new Promise<void>(resolve => { done = resolve })
    this.writes.set(file,current)
    try {
      await previous
      return await this.write(file,row)
    } finally {
      done()
      if (this.writes.get(file) === current) this.writes.delete(file)
    }
  }

  private async write(file: string, row: RecordRow): Promise<string | undefined> {
    const key = JSON.stringify([row.sessionID, row.callID])
    const part = {tool:row.tool,callID:row.callID}
    const eligible = row.callID && row.capture === "host" && !row.failed &&
      row.sessionID !== "unknown" && row.sessionID !== "." && row.sessionID !== ".." && /^[\w.-]+$/.test(row.sessionID)
    if (eligible && this.receipts.has(key)) {
      const existing = this.resolve(row.sessionID,part,row.output)
      if (existing) return existing
    }
    this.receipts.delete(key)
    const data = Buffer.from(JSON.stringify(row) + "\n")
    await mkdir(path.dirname(file), { recursive: true })
    // Reject directories and symlinks before creating a sibling lockfile.
    try {
      const existing = await lstat(file)
      if (!existing.isFile()) {
        const code = existing.isDirectory() ? "EISDIR" : "ELOOP"
        throw Object.assign(Error(`${code}: archive path must be a regular file`), { code })
      }
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code !== "ENOENT") throw err
    }
    const offset = await withFileLock(`${file}.lock`, async () => {
      const fd = await open(file, ARCHIVE_OPEN_FLAGS, 0o600)
      try {
        const stat = await fd.stat()
        if (!stat.isFile()) throw Error("archive path must be a regular file")
        let at = stat.size
        let payload = data
        if (at > 0) {
          const last = Buffer.alloc(1)
          const { bytesRead } = await fd.read(last, 0, 1, at - 1)
          if (bytesRead === 1 && last[0] !== 0x0a) {
            payload = Buffer.concat([Buffer.from("\n"), data])
            at += 1
          }
        }
        if (at - (payload.length - data.length) + payload.length > 64 * 1024 * 1024)
          throw Error("session archive full; retaining original output")
        if ((await fd.write(payload)).bytesWritten !== payload.length) throw Error("short archive write")
        return at
      } finally {
        await fd.close()
      }
    })
    if (eligible) {
      setBounded(this.receipts, key, {
        file, offset, size: data.length, id: hash(data).slice(0,32),
        fingerprint: hash(JSON.stringify([row.tool,row.output])),
      }, 4096)
      return this.resolve(row.sessionID,part,row.output)
    }
  }

  resolve(session: string, part: ToolPart, text: string): string | undefined {
    const receipt = this.receipts.get(JSON.stringify([session, callID(part)]))
    if (!receipt || receipt.fingerprint !== hash(JSON.stringify([part.tool ?? part.name ?? part.toolName,text]))) return
    // Verify the same LF-framed bytes that `log` hashes, even after rotation or concurrent appends.
    const { file, offset, size, id } = receipt
    try {
      const fd = openSync(file, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
      try {
        if (!fstatSync(fd).isFile()) return
        const data = Buffer.alloc(size)
        if (offset && (readSync(fd,data,0,1,offset-1) !== 1 || data[0] !== 10)) return
        let got = 0
        while (got < size) {
          const n = readSync(fd, data, got, size - got, offset + got)
          if (n <= 0) return
          got += n
        }
        if (hash(data).slice(0,32) === id) return id
      } finally {
        closeSync(fd)
      }
    } catch {
      return undefined
    }
  }
}
