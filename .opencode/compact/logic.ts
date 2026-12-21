import { createHash } from "node:crypto"

export const THRESHOLD = 200_000
export const HAIKU_THRESHOLD = 90_000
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
  id?: string
  callID?: string
  toolCallId?: string
  toolCallID?: string
  tool_use_id?: string
  toolName?: string
  tool?: string
  name?: string
}

export type ToolSignature = {
  tool: string
  argsKey: string
  failed: boolean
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
  // Set on the first step after a finished compaction.
  afterCompaction?: true
  // One plugin process. A change inside a session is a restart.
  run?: string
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
  const exit = (event?.result as {metadata?:{exit?:unknown}})?.metadata?.exit
  if (typeof exit === "number" && exit !== 0) return true
  return EXEC_FAILURE_RE.test(output) || UPPER_FAIL_RE.test(output)
}

export type Notice = { hash: string; texts: string[] }
// Message index to the notices replayed after it.
export type Notices = ReadonlyMap<number, Notice>
type Message = { role?: unknown; content?: unknown }

// Message IDs differ in a fork and are not sent, so identify a message by what is.
export const noticeHash = (message: Message): string =>
  createHash("sha256").update(JSON.stringify([message.role, message.content])).digest("hex")

// Forget anchors whose message is gone, then anchor new texts to the last message.
// A retry of the same history keeps the notice it already sent.
export const anchorNotices = (messages: readonly Message[], anchors: Notices, texts: string[]): Notices => {
  const next = new Map([...anchors].filter(([index, notice]) =>
    index < messages.length && notice.hash === noticeHash(messages[index])))
  const last = messages.length - 1
  if (texts.length && last >= 0 && !next.has(last)) next.set(last, { hash: noticeHash(messages[last]), texts })
  return next
}

export const placeNotices = <M extends Message>(messages: readonly M[], anchors: Notices): (M | Message)[] =>
  messages.flatMap((message, index) => {
    const notice = anchors.get(index)
    if (!notice || notice.hash !== noticeHash(message)) return [message]
    return [message, ...notice.texts.map((text) => (
      { role: "user", content: [{ type: "text", text: `[agent-compact notice] ${text}` }] }))]
  })

const DIAGNOSTIC = /\b(?:error|warn(?:ing)?|fail(?:ed|ure)?|panic(?:ked)?|exception|traceback|denied|receipt)\b|log=|exit[=:]/i

// List files by folder: "src/ a.ts b.ts". Every name is kept, or the caller gets null.
export function groupPaths(text: string): string | null {
  const paths = text.replace(/\n$/,"").split("\n")
  if (new Set(paths).size !== paths.length) return null
  const folders = new Map<string,string[]>()
  for (const file of paths) {
    // Git quotes unusual names. Spaces would make the short form ambiguous.
    if (!file || /[\s"]/.test(file) || file.endsWith("/")) return null
    const cut = file.lastIndexOf("/")+1
    const folder = file.slice(0,cut) || "./"
    const names = folders.get(folder)
    if (names) names.push(file.slice(cut))
    else folders.set(folder,[file.slice(cut)])
  }
  return `[${paths.length} files by folder]\n${Array.from(folders,([folder,names])=>`${folder} ${names.join(" ")}`).join("\n")}`
}
// About 500 tokens. A longer listing costs more than it is likely to save.
const GROUPED_MAX = 2000

// Only reduce simple, complete text. Never summarize explicit evidence retrieval,
// mixed content, diagnostics or calls whose exit status is unknown.
export function firstDelivery(tool: string, command: unknown, result: unknown, text: string,
                              receipt?: string, duplicate = false, coveringRead?: string): string | undefined {
  if (!receipt || !/^[a-f0-9]{32}$/.test(receipt) || !result || typeof result !== "object") return
  const {content,metadata} = result as {content?: TextBlock[]; metadata?: {exit?: number; truncated?: boolean}}
  if (!Array.isArray(content) || content.length !== 1 || content[0]?.type !== "text" ||
      content[0].text !== text || metadata?.truncated !== false) return
  const recover = `bin/agent log read ${receipt} --kind record`
  if (tool === "read" && duplicate && text.length > 120) return `[unchanged; ${recover}]`
  if (tool === "shell" && text.length >= MASK_MIN_CHARS && metadata.exit === 0 && typeof command === "string" &&
      /^git (?:ls-files|ls-tree)(?: [\w./:@^~-]+)*$/.test(command)) {
    const grouped = groupPaths(text)
    if (grouped && grouped.length <= GROUPED_MAX) return grouped.length < text.length ? grouped : undefined
  }
  if ((tool !== "shell" && !coveringRead) || text.length < MASK_MIN_CHARS || DIAGNOSTIC.test(text)) return
  if (tool === "read" && coveringRead) return retainedTail(text,coveringRead,recover)
  if (tool !== "shell" || metadata.exit !== 0 ||
      typeof command !== "string" || !/^git (?:ls-files|ls-tree|shortlog|rev-list|log --oneline)(?: [\w./:@^~-]+)*$/.test(command)) return
  return `${text.slice(0,200)}\n[… ${text.length} chars total; ${recover} …]\n${text.slice(-160)}`
}

// Only complete native reads ending on the same line. Compare the entire
// numbered suffix, including whitespace, before referring to an earlier span.
function retainedTail(text: string, prior: string, recover: string): string | undefined {
  const header = /^Read file (.+), lines ([1-9]\d*)-([1-9]\d*)\n/
  const now = header.exec(text)
  const old = header.exec(prior)
  if (!now || !old || now[1] !== old[1] || now[3] !== old[3] || +now[2] <= +old[2]) return
  const start = Number(now[2])
  const end = Number(now[3])
  const first = Number(old[2])
  const lines = prior.slice(old[0].length).split("\n")
  if (!Number.isSafeInteger(end) || end-start < 4 || lines.length !== end-first+1 ||
      !lines.every((line,i)=>line.startsWith(`${first+i}: `)) ||
      !prior.endsWith("\n"+text.slice(now[0].length)) || !text.startsWith(now[0]+`${start}: `)) return
  const result = `${now[0]}${lines[start-first]}\n[lines ${start+1}-${end-1}: see latest retained read ${first}-${end}; ${recover}]\n${lines[lines.length-1]}`
  if (result.length+MASK_MIN_CHARS/2 < text.length) return result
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
// The native read still runs. This only locates a candidate for exact output
// and retained-history verification. Keep unknown options and literal spaces.
export function nativeReadRange(input: Record<string, unknown>) {
  const options = {offset:1,...input}
  return Object.entries(options).sort(([a],[b])=>a<b?-1:a>b?1:0)
}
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
  extra?: { model?: string | null; branch?: string | null; afterCompaction?: boolean; run?: string },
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
  ...(extra?.afterCompaction ? { afterCompaction: true as const } : {}),
  ...(extra?.run !== undefined ? { run: extra.run } : {}),
})

// Why a step could or could not reuse the session's cache. Keep in step with
// bin/retrieval/usage.py; both run .opencode/compact/steps.fixture.json.
export const SPIKE_TOKENS = 20_000
export const STORM_STEPS = 3
export type StepClass = "cold" | "reset" | "idle" | "warm" | "unknown"
export type StepRow = {
  ts?: string
  input?: number | null
  cacheRead?: number | null
  cacheWrite?: number | null
  model?: string | null
  compacted?: boolean
  afterCompaction?: boolean
  cacheTtl?: number | null
}

// A configured cache lifetime such as "1h", in seconds.
export const ttlSeconds = (value: unknown): number | undefined => {
  const found = typeof value === "string" ? /^(\d+)(ms|s|m|h|d)$/.exec(value) : null
  if (!found) return
  const seconds = Number(found[1]) * { ms: 0.001, s: 1, m: 60, h: 3600, d: 86400 }[found[2] as "ms" | "s" | "m" | "h" | "d"]
  return seconds >= 1 ? Math.floor(seconds) : undefined
}

const stepCounters = (row: StepRow): [number, number, number] | null => {
  const values = [row.input, row.cacheRead, row.cacheWrite]
  if (!values.every((v) => Number.isInteger(v) && (v as number) >= 0)) return null
  return values.some((v) => v !== 0) ? (values as [number, number, number]) : null
}

// Only warm steps should have hit. A restart is still warm: the provider keeps
// the cache, so a miss there means that the prefix changed.
export const classifyStep = (previous: StepRow | undefined, row: StepRow): StepClass => {
  if (!stepCounters(row)) return "unknown"
  if (!previous) return "cold"
  if (row.afterCompaction === true || previous.compacted === true || (previous.model ?? null) !== (row.model ?? null)) return "reset"
  const lifetime = 1000 * (row.cacheTtl || (/claude/i.test(row.model ?? "") ? 5 : 30) * 60)
  return Date.parse(row.ts ?? "") - Date.parse(previous.ts ?? "") >= lifetime ? "idle" : "warm"
}

// A warm step that sent a large part of its context again at full price.
export const isWriteSpike = (kind: StepClass, row: StepRow): boolean => {
  const values = stepCounters(row)
  if (kind !== "warm" || !values) return false
  const [fresh, read, write] = values
  return fresh + write >= SPIKE_TOKENS && read * 2 < fresh + read + write
}

export type StormState = { previous?: StepRow; streak: number; tokens: number; since?: string }

// Alerts once per storm: on its third spike, then not again until a step without one.
export const trackStorm = (state: StormState, row: StepRow): { state: StormState; kind: StepClass; alert: boolean } => {
  const kind = classifyStep(state.previous, row)
  if (kind === "unknown") return { state, kind, alert: false }
  if (!isWriteSpike(kind, row)) return { state: { previous: row, streak: 0, tokens: 0 }, kind, alert: false }
  const streak = state.streak + 1
  return {
    state: {
      previous: row,
      streak,
      tokens: state.tokens + (row.input ?? 0) + (row.cacheWrite ?? 0),
      since: state.streak ? state.since : row.ts,
    },
    kind,
    alert: streak === STORM_STEPS,
  }
}
