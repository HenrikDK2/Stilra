export const THRESHOLD = 200_000
export const KEEP_RECENT_TOOLS = 10
export const MASK_QUANTUM = 5
export const MASK_MIN_CHARS = 600
export const STUCK_REPEAT_LIMIT = 3

export type StepTokens = {
  input: number
  output?: number
  cache: { read: number; write: number }
}

export type ToolPart = {
  type?: string
  tool?: string
  name?: string
  content?: string
  output?: string
  result?: string
}

export type ChatMessage = {
  role?: string
  parts?: ToolPart[]
  content?: string | ToolPart[]
}

export type ToolSignature = {
  tool: string
  argsKey: string
  failed: boolean
}

export type MaskStats = {
  maskedCount: number
  savedChars: number
  watermark: number
}

export type StepMetric = {
  ts: string
  sessionID: string
  input: number
  output: number
  cacheRead: number
  cacheWrite: number
  context: number
  maskedChars: number
  compacted: boolean
  stuck: boolean
}

export const contextOf = (t: StepTokens): number =>
  t.input + t.cache.read + t.cache.write

// Decides whether a finished step should trigger compaction. `pending` holds
// sessions with a compaction already requested and not yet ended.
export const shouldCompact = (
  t: StepTokens,
  pending: ReadonlySet<string>,
  sessionID: string,
): boolean => !pending.has(sessionID) && contextOf(t) >= THRESHOLD

const isToolResultPart = (part: ToolPart): boolean =>
  part.type === "tool-result" || part.type === "tool_result" || part.type === "tool"

const readPartText = (part: ToolPart): { field: "output" | "content" | "result"; text: string } | null => {
  if (typeof part.output === "string") return { field: "output", text: part.output }
  if (typeof part.content === "string") return { field: "content", text: part.content }
  if (typeof part.result === "string") return { field: "result", text: part.result }
  return null
}

// Quantized watermark keeps the masked prefix byte-identical for `quantum` tool
// turns at a time so provider prompt caches stay warm while bounding context size.
export const maskWatermark = (
  totalTools: number,
  keepRecent = KEEP_RECENT_TOOLS,
  quantum = MASK_QUANTUM,
): number => {
  const excess = totalTools - keepRecent
  if (excess < quantum || quantum <= 0) return 0
  return Math.floor(excess / quantum) * quantum
}

// Masks bulky tool outputs older than the quantized watermark on outgoing model
// messages only. Full outputs remain searchable in target/agent-records/<id>.jsonl.
export const maskMessages = (
  messages: ChatMessage[],
  sessionID: string,
  keepRecent = KEEP_RECENT_TOOLS,
  quantum = MASK_QUANTUM,
  minChars = MASK_MIN_CHARS,
): MaskStats => {
  const targets: Array<{ part: ToolPart; index: number }> = []
  let idx = 0
  for (const msg of messages) {
    const list = Array.isArray(msg.parts)
      ? msg.parts
      : Array.isArray(msg.content)
        ? msg.content
        : null
    if (!list) continue
    for (const part of list) {
      if (isToolResultPart(part)) {
        targets.push({ part, index: idx })
        idx += 1
      }
    }
  }

  const watermark = maskWatermark(targets.length, keepRecent, quantum)
  if (watermark === 0) return { maskedCount: 0, savedChars: 0, watermark: 0 }

  let maskedCount = 0
  let savedChars = 0
  for (const { part, index } of targets) {
    if (index >= watermark) break
    const found = readPartText(part)
    if (!found || found.text.length < minChars) continue
    if (found.text.startsWith("[masked tool #")) continue
    const toolName = part.tool ?? part.name ?? "tool"
    const stub = `[masked tool #${index} (${toolName}, ${found.text.length} chars) — read target/agent-records/${sessionID}.jsonl if needed]`
    savedChars += Math.max(0, found.text.length - stub.length)
    part[found.field] = stub
    maskedCount += 1
  }
  return { maskedCount, savedChars, watermark }
}

// Deterministic loop guard: flags repeated identical failing tool calls.
export const detectStuck = (
  history: readonly ToolSignature[],
  limit = STUCK_REPEAT_LIMIT,
): ToolSignature | null => {
  if (limit <= 1 || history.length < limit) return null
  const tail = history.slice(-limit)
  const last = tail[tail.length - 1]
  if (!last.failed) return null
  const allMatch = tail.every(
    (entry) => entry.failed && entry.tool === last.tool && entry.argsKey === last.argsKey,
  )
  return allMatch ? last : null
}

export const buildStepMetric = (
  sessionID: string,
  tokens: StepTokens,
  maskedChars: number,
  compacted: boolean,
  stuck: boolean,
  ts = new Date().toISOString(),
): StepMetric => ({
  ts,
  sessionID,
  input: tokens.input,
  output: tokens.output ?? 0,
  cacheRead: tokens.cache.read,
  cacheWrite: tokens.cache.write,
  context: contextOf(tokens),
  maskedChars,
  compacted,
  stuck,
})
