export const THRESHOLD = 200_000
export const HAIKU_THRESHOLD = 90_000
export const KEEP_RECENT_TOOLS = 10
export const MASK_QUANTUM = 5
export const MASK_MIN_CHARS = 600
export const STUCK_REPEAT_LIMIT = 3
export const FAILURE_STREAK_LIMIT = 5
export const MAX_SESSION_ENTRIES = 200

export type StepTokens = {
  input: number
  output?: number
  cache: { read: number; write: number }
}

export type TextBlock = {
  type?: string
  text?: string
}

export type ToolPart = {
  type?: string
  tool?: string
  name?: string
  content?: string | TextBlock[]
  output?: string | { value?: unknown; text?: unknown; output?: unknown }
  result?: string | { value?: unknown; text?: unknown; output?: unknown }
  state?: {
    output?: string | { value?: unknown; text?: unknown }
  }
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
  output: number | null
  cacheRead: number
  cacheWrite: number
  context: number
  maskedChars: number
  compacted: boolean
  stuck: boolean
  model?: string | null
  branch?: string | null
}

export type ToolAfterEvent = {
  status?: string
  result?: unknown
  error?: unknown
  output?: unknown
}

export const contextOf = (t: StepTokens): number =>
  t.input + t.cache.read + t.cache.write

// Lower soft compaction ceiling for cheap-tier models with steep input pricing cliffs (e.g. Haiku >100k).
export const thresholdForModel = (model?: string | null): number =>
  typeof model === "string" && /haiku/i.test(model) ? HAIKU_THRESHOLD : THRESHOLD

// Decides whether a finished step should trigger compaction. `pending` holds
// sessions with a compaction already requested and not yet ended.
export const shouldCompact = (
  t: StepTokens,
  pending: ReadonlySet<string>,
  sessionID: string,
  threshold = THRESHOLD,
): boolean => !pending.has(sessionID) && contextOf(t) >= threshold

// Bounded Map helper (LRU/FIFO eviction) to prevent unbounded memory growth across sessions.
export const setBounded = <K, V>(
  map: Map<K, V>,
  key: K,
  value: V,
  maxSize = MAX_SESSION_ENTRIES,
): void => {
  if (map.has(key)) {
    map.delete(key)
  } else if (map.size >= maxSize && maxSize > 0) {
    const oldest = map.keys().next()
    if (!oldest.done) map.delete(oldest.value)
  }
  if (maxSize > 0) map.set(key, value)
}

const stringifyStructured = (raw: unknown): string => {
  if (typeof raw === "string") return raw
  if (raw == null) return ""
  if (typeof raw === "object") {
    const obj = raw as Record<string, unknown>
    if (typeof obj.output === "string") return obj.output
    if (typeof obj.text === "string") return obj.text
    if (typeof obj.value === "string") return obj.value
    if (typeof obj.message === "string") return obj.message
    if (typeof obj.content === "string") return obj.content
    if (Array.isArray(obj.content)) {
      const joined = obj.content
        .filter((item): item is TextBlock => Boolean(item) && typeof item === "object")
        .map((item) => (typeof item.text === "string" ? item.text : ""))
        .filter(Boolean)
        .join("\n")
      if (joined.length > 0) return joined
    }
  }
  try {
    return JSON.stringify(raw) ?? ""
  } catch {
    return String(raw)
  }
}

// Extracts tool output from OpenCode V2 execute.after events (`status === "completed" ? result : error`),
// falling back to `output` for backwards compatibility.
export const extractToolOutput = (event: ToolAfterEvent | null | undefined): string => {
  if (!event || typeof event !== "object") return ""
  if (event.status === "completed") {
    if (event.result !== undefined) return stringifyStructured(event.result)
    if (event.output !== undefined) return stringifyStructured(event.output)
    return ""
  }
  if (event.status === "error") {
    if (event.error !== undefined) return stringifyStructured(event.error)
    if (event.output !== undefined) return stringifyStructured(event.output)
    return ""
  }
  if (event.result !== undefined) return stringifyStructured(event.result)
  if (event.error !== undefined) return stringifyStructured(event.error)
  if (event.output !== undefined) return stringifyStructured(event.output)
  return ""
}

const EXEC_FAILURE_RE = /(?:^|[\s:])(?:error\[E\d+\]|exit code [1-9]\d*|command failed)/i
const UPPER_FAIL_RE = /(?:^|[\s:])FAIL(?:\s+|$)/
const EXEC_TOOLS = new Set(["shell", "bash", "execute", "subagent", "task"])

export const isExecTool = (tool: string): boolean => EXEC_TOOLS.has(tool)

export const isToolFailure = (
  event: ToolAfterEvent | null | undefined,
  output: string,
  inspectOutput = true,
): boolean => {
  if (event?.status === "error" || Boolean(event?.error)) return true
  if (!inspectOutput) return false
  return EXEC_FAILURE_RE.test(output) || UPPER_FAIL_RE.test(output)
}

const isToolResultPart = (part: ToolPart): boolean =>
  part.type === "tool-result" || part.type === "tool_result" || part.type === "tool"

type PartLocation =
  | { kind: "flat"; field: "output" | "content" | "result"; text: string }
  | { kind: "output.value"; text: string }
  | { kind: "output.text"; text: string }
  | { kind: "state.output"; text: string }
  | { kind: "state.output.value"; text: string }
  | { kind: "content.blocks"; text: string }

export const readPartText = (part: ToolPart): PartLocation | null => {
  if (typeof part.output === "string") {
    return { kind: "flat", field: "output", text: part.output }
  }
  if (part.output && typeof part.output === "object") {
    if (typeof part.output.value === "string") {
      return { kind: "output.value", text: part.output.value }
    }
    if (typeof part.output.text === "string") {
      return { kind: "output.text", text: part.output.text }
    }
  }
  if (part.state && typeof part.state === "object") {
    if (typeof part.state.output === "string") {
      return { kind: "state.output", text: part.state.output }
    }
    if (part.state.output && typeof part.state.output === "object" && typeof part.state.output.value === "string") {
      return { kind: "state.output.value", text: part.state.output.value }
    }
  }
  if (typeof part.content === "string") {
    return { kind: "flat", field: "content", text: part.content }
  }
  if (Array.isArray(part.content)) {
    const texts = part.content
      .filter((b): b is TextBlock => Boolean(b) && typeof b === "object" && typeof b.text === "string")
      .map((b) => b.text as string)
    if (texts.length > 0) {
      return { kind: "content.blocks", text: texts.join("\n") }
    }
  }
  if (typeof part.result === "string") {
    return { kind: "flat", field: "result", text: part.result }
  }
  return null
}

export const writePartText = (part: ToolPart, loc: PartLocation, stub: string): void => {
  switch (loc.kind) {
    case "flat":
      part[loc.field] = stub
      return
    case "output.value":
      if (part.output && typeof part.output === "object") part.output.value = stub
      return
    case "output.text":
      if (part.output && typeof part.output === "object") part.output.text = stub
      return
    case "state.output":
      if (part.state) part.state.output = stub
      return
    case "state.output.value":
      if (part.state?.output && typeof part.state.output === "object") part.state.output.value = stub
      return
    case "content.blocks":
      part.content = [{ type: "text", text: stub }]
      return
  }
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
// messages only. Full outputs remain searchable in <recordsDir>/<id>.jsonl.
export const maskMessages = (
  messages: ChatMessage[],
  sessionID: string,
  keepRecent = KEEP_RECENT_TOOLS,
  quantum = MASK_QUANTUM,
  minChars = MASK_MIN_CHARS,
  recordsDir = "target/agent-records",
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

  const recordPath = `${recordsDir.replace(/\/+$/, "")}/${sessionID}.jsonl`
  let maskedCount = 0
  let savedChars = 0
  let emittedPath = false
  for (const { part, index } of targets) {
    if (index >= watermark) break
    const found = readPartText(part)
    if (!found) continue
    if (found.text.startsWith("[masked #") || found.text.startsWith("[masked tool #")) {
      if (found.text.includes(" — full: ") || found.text.includes(recordPath)) emittedPath = true
      continue
    }
    if (found.text.length < minChars) continue
    const toolName = part.tool ?? part.name ?? "tool"
    const stub = emittedPath
      ? `[masked #${index} ${toolName} ${found.text.length}c]`
      : `[masked #${index} ${toolName} ${found.text.length}c — full: ${recordPath}]`
    emittedPath = true
    savedChars += Math.max(0, found.text.length - stub.length)
    writePartText(part, found, stub)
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

// Broader loop guard: flags consecutive failing calls even when commands vary slightly.
export const detectFailureStreak = (
  history: readonly ToolSignature[],
  limit = FAILURE_STREAK_LIMIT,
): ToolSignature | null => {
  if (limit <= 1 || history.length < limit) return null
  const tail = history.slice(-limit)
  return tail.every((entry) => entry.failed) ? tail[tail.length - 1] : null
}

const READ_TOOLS = new Set(["read", "view_file", "read_file"])
const MUTATING_TOOLS = new Set(["edit", "write", "patch", "replace", "shell", "bash", "apply_patch"])

// Returns a normalized file+range key for read calls so repeated unchanged reads can be flagged.
export const extractReadKey = (
  tool: string,
  input: Record<string, unknown> | null | undefined,
): string | null => {
  if (!READ_TOOLS.has(tool) || !input || typeof input !== "object") return null
  const rawPath = input.filePath ?? input.file_path ?? input.path ?? input.AbsolutePath
  if (typeof rawPath !== "string" || rawPath.trim().length === 0) return null
  const start = input.offset ?? input.start ?? input.StartLine ?? ""
  const end = input.limit ?? input.end ?? input.EndLine ?? ""
  const normalizedPath = rawPath.trim().replace(/^(?:\.\/)+/, "")
  if (normalizedPath.length === 0) return null
  return `${normalizedPath}:${String(start)}-${String(end)}`
}

export const isMutatingTool = (tool: string): boolean => MUTATING_TOOLS.has(tool)

export const buildStepMetric = (
  sessionID: string,
  tokens: StepTokens,
  maskedChars: number,
  compacted: boolean,
  stuck: boolean,
  ts = new Date().toISOString(),
  extra?: { model?: string | null; branch?: string | null },
): StepMetric => ({
  ts,
  sessionID,
  input: tokens.input,
  output: tokens.output ?? null,
  cacheRead: tokens.cache.read,
  cacheWrite: tokens.cache.write,
  context: contextOf(tokens),
  maskedChars,
  compacted,
  stuck,
  ...(extra?.model !== undefined ? { model: extra.model } : {}),
  ...(extra?.branch !== undefined ? { branch: extra.branch } : {}),
})
