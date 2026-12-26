import { createHash } from "node:crypto"
import { canTrimDiff, compactUnifiedDiff, splitSingleCommand } from "./hidden.ts"
export { compactUnifiedDiff } from "./hidden.ts"

export const THRESHOLD = 300_000
export const CLOUD_THRESHOLD = 400_000
// Models that charge the whole request more above a limit stay below it, wherever they run.
export const HAIKU_THRESHOLD = 90_000 // 5x above 100k
export const GPT_THRESHOLD = 250_000 // 2x above 272k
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
  tool?: string
  status?: string
  result?: unknown
  error?: unknown
  output?: unknown
}

export const contextOf = (t: StepTokens): number =>
  t.input + t.cache.read + t.cache.write

// The same markers as is_cloud in bin/agent harness sync.
export const isCloud = (env: Record<string, string | undefined> = process.env): boolean =>
  env.HARNESS_CLOUD === "1" || (env.HARNESS_CLOUD !== "0" && env.CLAUDE_CODE_REMOTE === "true")

const NON_CLIFF_MODEL_RE = /(?:^|\/)(?:(?:claude-)?(?:sonnet|opus|fable)\b|gemini-(?:4\b|helium\b))/i

// An unknown model may have a price limit, so it gets the GPT one.
export const thresholdForModel = (model?: string | null, cloud = isCloud()): number => {
  if (typeof model === "string" && /haiku/i.test(model)) return HAIKU_THRESHOLD
  if (typeof model !== "string" || /gpt-/i.test(model) || !NON_CLIFF_MODEL_RE.test(model)) return GPT_THRESHOLD
  return cloud ? CLOUD_THRESHOLD : THRESHOLD
}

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
  command?: unknown,
): boolean => {
  if (event?.status === "error" || Boolean(event?.error)) return true
  if (!inspectOutput) return false
  const exit = (event?.result as {metadata?:{exit?:unknown}})?.metadata?.exit
  if (exit === 1 && typeof command === "string" &&
      ["", "(no output)\nExit code: 1", "agent: no matches"].includes(output.trim())) {
    const words = splitSingleCommand(command)
    if (words?.[0] === "bin/agent" && words[1] === "find" && words[2] &&
        (!words[2].startsWith("--as") || /^--as=(?:rg|grep|egrep|fgrep|git)$/.test(words[2]) && words.length > 3)) return false
  }
  if (typeof exit === "number") return exit !== 0
  return EXEC_FAILURE_RE.test(output) || UPPER_FAIL_RE.test(output)
}

export type Notice = { hash: string; texts: string[] }
// Message index to the notices replayed after it.
export type Notices = ReadonlyMap<number, Notice>
type Message = { role?: unknown; content?: unknown }

// Message IDs differ in a fork and are not sent, so identify a message by what is.
export const noticeHash = (message: Message | null | undefined): string => {
  let payload: string
  try {
    payload = JSON.stringify([message?.role, message?.content]) ?? "null"
  } catch {
    payload = `${String(message?.role)}:${String(message?.content)}`
  }
  return createHash("sha256").update(payload).digest("hex")
}

// Forget anchors whose message is gone, then anchor new texts to the last message.
// A retry of the same history keeps the notice it already sent.
export const anchorNotices = (messages: readonly Message[], anchors: Notices, texts: string[]): Notices => {
  const next = new Map([...anchors].filter(([index, notice]) =>
    index < messages.length && notice.hash === noticeHash(messages[index])))
  const last = messages.length - 1
  if (texts.length && last >= 0 && !next.has(last)) next.set(last, { hash: noticeHash(messages[last]), texts })
  return next
}

export const placeNotices = <M extends Message>(messages: readonly M[], anchors: Notices): (M | Message)[] => {
  if (!anchors.size) return [...messages]
  return messages.flatMap((message, index) => {
    const notice = anchors.get(index)
    if (!notice || notice.hash !== noticeHash(message)) return [message]
    return [message, ...notice.texts.map((text) => (
      { role: "user", content: [{ type: "text", text: `[agent-compact notice] ${text}` }] }))]
  })
}

const DIAGNOSTIC = /\b(?:error|warn(?:ing)?|fail(?:ed|ure)?|panic(?:ked)?|exception|traceback|denied|receipt)\b|log=|exit[=:]/i

// List files by folder: "src/ a.ts b.ts". Every name is kept, or the caller gets null.
export function groupPaths(text: string): string | null {
  const paths = text.replace(/\n$/,"").split("\n")
  if (new Set(paths).size !== paths.length) return null
  const folders = new Map<string,string[]>()
  const seen = new Set<string>()
  for (const file of paths) {
    // Git quotes unusual names. Spaces would make the short form ambiguous.
    if (!file || /[\s"]/.test(file) || file.endsWith("/")) return null
    const cut = file.lastIndexOf("/")+1
    const folder = file.slice(0,cut) || "./"
    const name = file.slice(cut)
    const key = `${folder}\0${name}`
    if (seen.has(key)) return null
    seen.add(key)
    const names = folders.get(folder)
    if (names) names.push(name)
    else folders.set(folder,[name])
  }
  return `[${paths.length} files by folder]\n${Array.from(folders,([folder,names])=>`${folder} ${names.join(" ")}`).join("\n")}`
}
// About 900 tokens. A longer listing costs more than it is likely to save.
const GROUPED_MAX = 3600
const GIT_PREFIX = String.raw`git(?: (?:-C [\w./-]+|--no-pager))*`
const GIT_LIST_RE = new RegExp(`^${GIT_PREFIX} (?:ls-files|ls-tree)(?: [\\w./:@^~=-]+)*$`)
const GIT_COMMIT_LOG_RE = new RegExp(`^${GIT_PREFIX} (?:shortlog|rev-list|log --oneline)(?: [\\w./:@^~=-]+)*$`)
const COMMIT_LINE_RE = /^[0-9a-f]{7,40} /i
const isOnelineLog = (text: string): boolean => {
  const lines = text.trim().split("\n").filter(Boolean)
  return lines.length > 0 && lines.every(line => COMMIT_LINE_RE.test(line))
}
const DIFF_STUB_MIN_CHARS = 600
const MAX_DIFF_STREAK = 4
const MAX_DIFF_EDIT_DIST = 120
const DIFF_CTX = 2
const READ_HEADER_RE = /^Read file (.+), lines ([1-9]\d*)-([1-9]\d*)\n/
const DIFF_STUB_RE = /^Read file (.+), lines ([1-9]\d*)-([1-9]\d*)\n\[diff vs retained read ([1-9]\d*)-([1-9]\d*); [^\n]+\]\n/

export const isDiffStub = (text: string): boolean => DIFF_STUB_RE.test(text)

export function readOnlyCommand(command: unknown): boolean {
  if (typeof command !== "string") return false
  const words = splitSingleCommand(command)
  if (!words) return false
  if (words[0] === "bin/agent") return /^(find|outline|symbol|section|crates)$/.test(words[1] ?? "")
  if (words[0] !== "git" || words.some(word => /^--(?:output(?:=|$)|ext-diff$|exec-path)/.test(word))) return false
  let i = 1
  while (words[i] === "--no-pager" || words[i] === "-C") i += words[i] === "-C" ? 2 : 1
  return /^(status|diff|show)$/.test(words[i] ?? "")
}

function markdownContents(text: string, receipt: string, recover: string): string | undefined {
  if (text.length <= 8_000) return
  const rows: string[] = []
  let count = 0
  for (const line of text.replace(/\n$/, "").split("\n")) {
    count++
    if (rows.length < 60 && /^#{1,3} /.test(line)) rows.push(`${count}: ${line}`)
  }
  if (rows.length < 5) return
  const toc = `[markdown ${count} lines, ${Buffer.byteLength(text)} bytes; full: ${recover}; search: bin/agent log find QUERY ${receipt} --kind record]\n${rows.join("\n")}`
  if (toc.length * 4 < text.length) return toc
}

// Only reduce simple, complete text. Never summarize explicit evidence retrieval,
// mixed content, diagnostics or calls whose exit status is unknown.
// Extra trailing text blocks appended by execute.after (lookup/enclosing/hidden/skipped notes)
// stay untouched because extractToolOutput captured content[0].text before those notes were added.
export function firstDelivery(
  tool: string,
  command: unknown,
  result: unknown,
  text: string,
  receipt?: string,
  duplicate = false,
  coveringRead?: string | readonly string[],
  diffBase?: string,
  diffStreak = 0,
  agentRead?: NumberedRead,
): string | undefined {
  if (!receipt || !/^[a-f0-9]{32}$/.test(receipt) || !result || typeof result !== "object") return
  const {content,metadata} = result as {content?: TextBlock[]; metadata?: {exit?: number; truncated?: boolean}}
  if (!Array.isArray(content) || content.length < 1 || content[0]?.type !== "text" ||
      content[0].text !== text || hasPartialFlags({result})) return
  if (tool === "webfetch" && metadata?.exit !== undefined && metadata.exit !== 0) return
  if (tool === "shell" && !agentRead) agentRead = parseAgentRead(command,text)
  const lookup = tool === "shell" && metadata?.exit === 0 && (agentRead || readOnlyCommand(command))
  if (!isWholeResult(tool,{result},text) && !(metadata?.truncated === undefined && (lookup || tool === "webfetch" || tool === "shell" && metadata?.exit === 0 && canTrimDiff(command)))) return
  if (content.some(block => block?.type !== "text" || typeof block.text !== "string")) return
  const recover = `bin/agent log read ${receipt} --kind record`
  if (duplicate && ((tool === "read" || agentRead && lookup) && text.length > 120 ||
      (lookup || tool === "webfetch") && Buffer.byteLength(text) > 200)) return `[unchanged; ${recover}]`
  if (tool === "webfetch") return markdownContents(text,receipt,recover)
  if (tool === "shell" && metadata?.exit === 0 && text.includes("@@ -") && canTrimDiff(command))
    return compactUnifiedDiff(text, recover)
  if (tool === "shell" && text.length >= MASK_MIN_CHARS && metadata?.exit === 0 && typeof command === "string" &&
      GIT_LIST_RE.test(command)) {
    const grouped = groupPaths(text)
    if (grouped && grouped.length <= GROUPED_MAX) return grouped.length < text.length ? grouped : undefined
  }
  const commitLog = tool === "shell" && metadata?.exit === 0 && typeof command === "string" && GIT_COMMIT_LOG_RE.test(command)
  const isLogCmd = commitLog && /\blog --oneline\b/.test(command)
  const skipDiag = commitLog && (!isLogCmd || isOnelineLog(text))
  const covers = typeof coveringRead === "string" ? [coveringRead] : coveringRead
  if ((tool === "read" || lookup && agentRead) && covers) {
    for (const cover of covers) {
      const sub = retainedTail(text, cover, recover, agentRead)
      if (sub) return sub
    }
  }
  if (tool === "read" && diffBase && diffStreak < MAX_DIFF_STREAK && text.length >= DIFF_STUB_MIN_CHARS) {
    const stub = unifiedDiffStub(text, diffBase, recover)
    if (stub) return stub
  }
  if (tool === "read" && covers) return trimOverlapRead(text, covers, recover)
  if (tool !== "shell" || text.length < MASK_MIN_CHARS || metadata?.exit !== 0 || typeof command !== "string") return
  if ((!skipDiag && DIAGNOSTIC.test(text)) || (!commitLog && !GIT_LIST_RE.test(command))) return
  const summary = `${text.slice(0,200)}\n[… ${text.length} chars total; ${recover} …]\n${text.slice(-160)}`
  return summary.length < text.length ? summary : undefined
}

type NumberedRead = {
  path: string
  header: string
  start: number
  end: number
  /** The lines without their numbers. */
  raw: string[]
  /** What follows the last line, with its line break: a page that ends early says where to go on. */
  footer: string
}
const READ_FOOTER_RE = /^\[Output truncated\. Continue reading with offset: (\d+)\]$/

export function parseNumberedRead(text: string): NumberedRead | undefined {
  const match = READ_HEADER_RE.exec(text)
  if (!match) return
  const start = Number(match[2])
  const end = Number(match[3])
  if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) || end < start) return
  const lines = text.slice(match[0].length).split("\n")
  const count = end - start + 1
  let footer = ""
  if (lines.length === count + 1 && Number(READ_FOOTER_RE.exec(lines[count]!)?.[1]) === end + 1) footer = `\n${lines.pop()!}`
  if (lines.length !== count) return
  const raw = new Array<string>(lines.length)
  for (let i = 0; i < lines.length; i++) {
    const prefix = `${start + i}: `
    if (!lines[i]!.startsWith(prefix)) return
    raw[i] = lines[i]!.slice(prefix.length)
  }
  return { path: match[1]!, header: match[0], start, end, raw, footer }
}

/** A single contiguous range. Keep shell notes only when the requested bounds are exact. */
export function parseAgentRead(command: unknown, text: string): NumberedRead | undefined {
  if (typeof command !== "string" || /[\r\n`$]/.test(command)) return
  const words = splitSingleCommand(command)
  if (words?.[0] !== "bin/agent" || words[1] !== "read" || !words[2] || words[2].startsWith("-")) return
  const header = /^@ (.+)\n/.exec(text)
  const spec = header && /^(.+):(\d+-\d+)$/.exec(words[2])
  const file = spec?.[1] ?? words[2]
  if (header && header[1] !== file || /[*?[\]{}~]/.test(file)) return
  const args = spec ? [spec[2]!, ...words.slice(3)] : words.slice(3)
  const range = args.length ? /^([1-9]\d*)-([1-9]\d*)$/.exec(args.join("-")) : undefined
  if (args.length && !range) return
  const prefix = header?.[0] ?? ""
  const rows = text.slice(prefix.length).split("\n")
  const start = Number(range?.[1] ?? (header && /^([1-9]\d*): /.exec(rows[0]!)?.[1]) ?? 1)
  const raw: string[] = []
  for (const row of rows) {
    const number = `${start + raw.length}: `
    if (!row.startsWith(number)) break
    raw.push(row.slice(number.length))
  }
  const end = start + raw.length - 1
  if (!raw.length || !Number.isSafeInteger(end) || range && end !== Number(range[2])) return
  const notes = rows.slice(raw.length)
  if (notes.some(row => /^(?:@ |\d+: )/.test(row) || row && !range)) return
  return {path:file, header:prefix, start, end, raw, footer: notes.length ? "\n" + notes.join("\n") : ""}
}

/** Represent verified shell rows in the same format as a native cover. */
export function numberedCover(page: NumberedRead): string {
  return `Read file ${page.path}, lines ${page.start}-${page.end}\n` +
    page.raw.map((line,i) => `${page.start+i}: ${line}`).join("\n")
}

/** Whether a read shows every line that its header names. The host also calls a page truncated when the file goes on. */
export const isCompleteNumberedRead = (output: string): boolean => parseNumberedRead(output) !== undefined

/** Whether the host marks any part of a result as cut, unfinished or saved elsewhere. */
export function hasPartialFlags(event: ToolAfterEvent | null | undefined): boolean {
  const structured = event?.result as { output?: unknown } | undefined
  return [event, event?.result, structured?.output, event?.output, event?.error].some((value) => {
    if (!value || typeof value !== "object") return false
    return [value, (value as { metadata?: unknown }).metadata].some((flags) => {
      if (!flags || typeof flags !== "object") return false
      const { partial, complete, outputPath, fullOutputPath } = flags as Record<string, unknown>
      return partial === true || complete === false || typeof outputPath === "string" || typeof fullOutputPath === "string"
    })
  })
}

const truncatedFlag = (event: ToolAfterEvent): unknown =>
  (event.result as { metadata?: { truncated?: unknown } } | undefined)?.metadata?.truncated

/** Whether a result holds everything it claims to: not cut, or one whole page of a longer file. */
export const isWholeResult = (tool: string, event: ToolAfterEvent, output: string): boolean =>
  truncatedFlag(event) === false || tool === "read" && isCompleteNumberedRead(output) && !hasPartialFlags(event)

// Strict suffix or interior sub-range of a visible native read. Compare the entire
// numbered slice, including whitespace, before referring to an earlier span.
function retainedTail(text: string, prior: string, recover: string, agentRead?: NumberedRead): string | undefined {
  const now = agentRead ?? parseNumberedRead(text)
  const old = parseNumberedRead(prior)
  if (!now || !old || now.path !== old.path) return
  const {start, end, raw} = now
  if (start < old.start || end > old.end) return
  if (raw.some((line, i) => line !== old.raw[start - old.start + i])) return
  if (start === old.start && end === old.end) {
    if (agentRead && text.length > 120) return `${now.header}[unchanged; ${recover}]${now.footer}`
    return
  }
  if (end-start < 4 || text.length < MASK_MIN_CHARS) return
  const result = `${now.header}${start}: ${raw[0]}\n[lines ${start+1}-${end-1}: see latest retained read ${old.start}-${old.end}; ${recover}]\n${end}: ${raw.at(-1)}${now.footer}`
  if (result.length + MASK_MIN_CHARS / 2 < text.length) return result
}

// Keep both edges of each run as anchors. Only elide rows whose numbers and
// entire contents match a visible span. Contained reads use retainedTail or diff.
const digitsOf = (n: number): number => n < 10 ? 1 : n < 100 ? 2 : n < 1000 ? 3 : n < 10000 ? 4 : n < 100000 ? 5 : String(n).length

export function trimOverlapRead(text: string, covers: readonly string[], recover: string): string | undefined {
  if (text.length < 400 || !covers.length) return
  const now = parseNumberedRead(text)
  if (!now) return
  // PERF: COMP1 — compute elided lengths arithmetically and format only emitted rows in trimOverlapRead.
  const spans = covers.map(parseNumberedRead).filter((span): span is NumberedRead =>
    !!span && span.path === now.path).sort((a,b) => a.start - b.start)
  let cursor = now.start
  const out: string[] = []
  const appendRange = (fromLine: number, toLineExcl: number) => {
    const parts: string[] = []
    for (let l = fromLine; l < toLineExcl; l++) parts.push(`${l}: ${now.raw[l - now.start]}`)
    out.push(parts.join("\n"))
  }
  for (const span of spans) {
    if (span.start <= now.start && span.end >= now.end) continue
    const end = Math.min(now.end, span.end)
    let line = Math.max(cursor, span.start)
    while (line <= end) {
      const start = line
      while (line <= end && now.raw[line-now.start] === span.raw[line-span.start]) line++
      if (line - start >= 20) {
        const note = `[lines ${start+1}-${line-2}: see latest retained read ${span.start}-${span.end}; ${recover}]`
        const fromIdx = start + 1 - now.start
        const toIdx = line - 1 - now.start
        let elidedLen = Math.max(0, toIdx - fromIdx - 1) // newlines between elided rows
        const threshold = note.length
        for (let k = fromIdx; k < toIdx && elidedLen <= threshold; k++) {
          elidedLen += digitsOf(now.start + k) + 2 + now.raw[k]!.length
        }
        if (elidedLen > threshold) {
          appendRange(cursor, start + 1)
          out.push(note)
          cursor = line - 1
        }
      }
      line++
    }
  }
  if (!out.length) return
  appendRange(cursor, now.end + 1)
  const result = now.header + out.join("\n") + now.footer
  if (text.length - result.length >= 400) return result
}

type DiffOp = { kind: "=" | "-" | "+"; text: string }

function myersDiff(a: readonly string[], b: readonly string[], maxD = MAX_DIFF_EDIT_DIST): DiffOp[] | null {
  const n = a.length
  const m = b.length
  const limit = Math.min(maxD, n + m)
  const v = new Int32Array(2 * limit + 1)
  const trace: Int32Array[] = []
  let found = -1
  for (let d = 0; d <= limit; d++) {
    // PERF: COMP1 — copy only active diagonal window [-d..d] into Myers trace instead of full 2*limit+1 array.
    trace.push(v.slice(limit - d, limit + d + 1))
    for (let k = -d; k <= d; k += 2) {
      const idx = limit + k
      const xStart = k === -d || (k !== d && v[idx - 1]! < v[idx + 1]!) ? v[idx + 1]! : v[idx - 1]! + 1
      let x = xStart
      let y = x - k
      while (x < n && y < m && a[x] === b[y]) { x++; y++ }
      v[idx] = x
      if (x >= n && y >= m) { found = d; break }
    }
    if (found >= 0) break
  }
  if (found < 0) return null
  const ops: DiffOp[] = []
  let x = n
  let y = m
  for (let d = found; d > 0; d--) {
    const prev = trace[d]!
    const k = x - y
    const prevK = k === -d || (k !== d && prev[d + k - 1]! < prev[d + k + 1]!) ? k + 1 : k - 1
    const prevX = prev[d + prevK]!
    const prevY = prevX - prevK
    while (x > prevX && y > prevY) {
      x--; y--
      ops.push({ kind: "=", text: a[x]! })
    }
    if (x === prevX) {
      y--
      ops.push({ kind: "+", text: b[y]! })
    } else {
      x--
      ops.push({ kind: "-", text: a[x]! })
    }
  }
  while (x > 0 && y > 0) {
    x--; y--
    ops.push({ kind: "=", text: a[x]! })
  }
  ops.reverse()
  return ops
}

// Hunk coordinates stay absolute even for an interior page. Use the same
// window to produce and apply a stub, without treating unread rows as deletions.
function diffWindow(base: NumberedRead, start: number, end: number) {
  if (start === base.start && end >= base.end) return base
  if (start < base.start || end > base.end || end < start) return
  return { start, raw: base.raw.slice(start - base.start, end - base.start + 1) }
}

function unifiedDiffStub(text: string, prior: string, recover: string): string | undefined {
  const curr = parseNumberedRead(text)
  const retained = parseNumberedRead(prior)
  if (!curr || !retained || curr.path !== retained.path) return
  const base = diffWindow(retained, curr.start, curr.end)
  if (!base) return
  let prefix = 0
  const maxPrefix = Math.min(base.raw.length, curr.raw.length)
  while (prefix < maxPrefix && base.raw[prefix] === curr.raw[prefix]) prefix++
  let suffix = 0
  const maxSuffix = Math.min(base.raw.length - prefix, curr.raw.length - prefix)
  while (suffix < maxSuffix && base.raw[base.raw.length - 1 - suffix] === curr.raw[curr.raw.length - 1 - suffix]) suffix++
  // Pure extensions use trimOverlapRead to show new numbered rows verbatim.
  if (prefix === base.raw.length) return
  const midA = base.raw.slice(prefix, base.raw.length - suffix)
  const midB = curr.raw.slice(prefix, curr.raw.length - suffix)
  const midOps = myersDiff(midA, midB)
  if (!midOps) return
  // PERF: COMP1 — trim unchanged prefix/suffix beyond DIFF_CTX and advance hunk positions in one O(N) pass.
  const keepPrefix = Math.min(prefix, DIFF_CTX)
  const skipPrefix = prefix - keepPrefix
  const keepSuffix = Math.min(suffix, DIFF_CTX)
  const ops: DiffOp[] = []
  for (let i = skipPrefix; i < prefix; i++) ops.push({ kind: "=", text: base.raw[i]! })
  for (let i = 0; i < midOps.length; i++) ops.push(midOps[i]!)
  const suffixStart = base.raw.length - suffix
  for (let i = suffixStart; i < suffixStart + keepSuffix; i++) ops.push({ kind: "=", text: base.raw[i]! })
  const changed: number[] = []
  for (let i = 0; i < ops.length; i++) if (ops[i]!.kind !== "=") changed.push(i)
  if (!changed.length) return
  const groups: [number, number][] = []
  for (const idx of changed) {
    const lo = Math.max(0, idx - DIFF_CTX)
    const hi = Math.min(ops.length - 1, idx + DIFF_CTX)
    const prev = groups.at(-1)
    if (prev && lo <= prev[1] + 1) prev[1] = Math.max(prev[1], hi)
    else groups.push([lo, hi])
  }
  const hunks: string[] = []
  let scanIdx = 0
  let curOld = base.start + skipPrefix
  let curNew = curr.start + skipPrefix
  for (const [lo, hi] of groups) {
    while (scanIdx < lo) {
      const k = ops[scanIdx++]!.kind
      if (k !== "+") curOld++
      if (k !== "-") curNew++
    }
    const oldPos = curOld
    const newPos = curNew
    let oldCount = 0
    let newCount = 0
    const body: string[] = []
    for (let i = lo; i <= hi; i++) {
      const op = ops[i]!
      if (op.kind !== "+") oldCount++
      if (op.kind !== "-") newCount++
      body.push(`${op.kind === "=" ? " " : op.kind}${op.text}`)
    }
    hunks.push(`@@ -${oldPos},${oldCount} +${newPos},${newCount} @@\n${body.join("\n")}`)
  }
  const stub = `${curr.header}[diff vs retained read ${retained.start}-${retained.end}; ${recover}]\n${hunks.join("\n")}${curr.footer}`
  return stub.length < text.length * 0.55 ? stub : undefined
}

/** Reconstructs the exact numbered native read from a visible base read and a diff stub. */
export function applyUnifiedDiffStub(prior: string, stub: string): string | undefined {
  const retained = parseNumberedRead(prior)
  const header = DIFF_STUB_RE.exec(stub)
  if (!retained || !header || header[1] !== retained.path) return
  if (Number(header[4]) !== retained.start || Number(header[5]) !== retained.end) return
  const newEnd = Number(header[3])
  const base = diffWindow(retained, Number(header[2]), newEnd)
  if (!base || !Number.isSafeInteger(newEnd)) return
  const lines = stub.slice(header[0].length).split("\n")
  // Every line of a hunk starts with a sign, so this can only be the footer.
  const footer = Number(READ_FOOTER_RE.exec(lines.at(-1)!)?.[1]) === newEnd + 1 ? `\n${lines.pop()!}` : ""
  const out: string[] = []
  let oldIdx = 0
  let i = 0
  while (i < lines.length) {
    const hunk = /^@@ -([1-9]\d*),(\d+) \+([1-9]\d*),(\d+) @@$/.exec(lines[i]!)
    if (!hunk) return
    const oldStart = Number(hunk[1]) - base.start
    const oldCount = Number(hunk[2])
    const newCount = Number(hunk[4])
    if (oldStart < oldIdx || oldStart > base.raw.length) return
    while (oldIdx < oldStart) out.push(base.raw[oldIdx++]!)
    if (Number(hunk[3]) !== base.start + out.length) return
    i++
    let seenOld = 0
    let seenNew = 0
    while (seenOld < oldCount || seenNew < newCount) {
      if (i >= lines.length) return
      const row = lines[i++]!
      const kind = row[0]
      const text = row.slice(1)
      if (kind === " ") {
        if (base.raw[oldIdx] !== text) return
        out.push(text)
        oldIdx++; seenOld++; seenNew++
      } else if (kind === "-") {
        if (base.raw[oldIdx] !== text) return
        oldIdx++; seenOld++
      } else if (kind === "+") {
        out.push(text)
        seenNew++
      } else {
        return
      }
    }
    if (seenOld !== oldCount || seenNew !== newCount) return
  }
  while (oldIdx < base.raw.length) out.push(base.raw[oldIdx++]!)
  if (out.length !== newEnd - base.start + 1) return
  return `Read file ${retained.path}, lines ${base.start}-${newEnd}\n${out.map((line, idx) => `${base.start + idx}: ${line}`).join("\n")}${footer}`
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
// lib/usage.py; both run .opencode/compact/steps.fixture.json.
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
  const ttl = typeof row.cacheTtl === "number" && Number.isFinite(row.cacheTtl) && row.cacheTtl > 0
    ? row.cacheTtl : (/(?:claude|opus|sonnet|haiku|fable)/i.test(row.model ?? "") ? 5 : 30) * 60
  const lifetime = 1000 * ttl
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
