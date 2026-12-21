import { createHash } from "node:crypto"
import { closeSync, openSync, readSync } from "node:fs"
import { mkdir, open } from "node:fs/promises"
import path from "node:path"
import { setBounded, type ToolAfterEvent, type ToolPart } from "./logic.ts"

type Identity = { id?: unknown; callID?: unknown; toolCallId?: unknown; toolCallID?: unknown; tool_use_id?: unknown }
type RecordRow = {
  ts: string; worktree: string; sessionID: string; tool: string; args: string
  failed: boolean; chars: number; output: string; callID?: string; capture: "partial" | "host"
}
type Receipt = { file: string; offset: number; size: number; id: string; fingerprint: string }

const hash = (data: string | Buffer): string => createHash("sha256").update(data).digest("hex")
export function callID(value: Identity): string | undefined {
  const id = value.callID ?? value.toolCallId ?? value.toolCallID ?? value.tool_use_id ?? value.id
  return typeof id === "string" && id.length ? id : undefined
}

function partial(value: unknown): boolean {
  if (!value || typeof value !== "object") return false
  const flags = value as Record<string, unknown>
  return flags.truncated === true || flags.partial === true || flags.complete === false ||
    typeof flags.outputPath === "string"
}

export function captureKind(event: ToolAfterEvent, output: string): RecordRow["capture"] {
  const structured = event.result as {output?:unknown} | undefined
  for (const value of [event,event.result,structured?.output,event.output,event.error]) {
    if (partial(value) || (value && typeof value === "object" && "metadata" in value && partial(value.metadata)))
      return "partial"
  }
  return /\btruncated\b|output saved to/i.test(output) ? "partial" : "host"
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
      row.sessionID !== "unknown" && /^[\w.-]+$/.test(row.sessionID)
    if (eligible && this.receipts.has(key)) {
      const existing = this.resolve(row.sessionID,part,row.output)
      if (existing) return existing
    }
    this.receipts.delete(key)
    const data = Buffer.from(JSON.stringify(row) + "\n")
    await mkdir(path.dirname(file), { recursive: true })
    const fd = await open(file, "a+", 0o600)
    let offset: number
    try {
      offset = (await fd.stat()).size
      if (offset+data.length>64*1024*1024) throw Error("session archive full; retaining original output")
      if ((await fd.write(data)).bytesWritten !== data.length) throw Error("short archive write")
    } finally {
      await fd.close()
    }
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
      const fd = openSync(file, "r")
      try {
        const data = Buffer.alloc(size)
        if (offset && (readSync(fd,data,0,1,offset-1) !== 1 || data[0] !== 10)) return
        if (readSync(fd,data,0,size,offset) === size && hash(data).slice(0,32) === id) return id
      } finally {
        closeSync(fd)
      }
    } catch {
      return undefined
    }
  }
}
