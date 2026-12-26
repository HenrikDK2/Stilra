import { closeSync, constants, fstatSync, openSync, readFileSync } from "node:fs"

const MAX_FILE = 8*1024*1024
const MAX_LINES = 8
const MAX_CHARS = 160
const MAX_DIFF = 20_000
const FAILING = /\b(?:error|fail(?:ed|ure)?|panic(?:ked)?|exception|traceback|fatal)\b|\b[A-Z]\w*Error\b/i

export const splitSingleCommand = (command: string): string[] | null => {
  const tokens: string[] = []
  let i = 0
  const len = command.length
  while (i < len) {
    while (i < len && (command[i] === " " || command[i] === "\t")) i += 1
    if (i >= len) break
    let token = ""
    while (i < len) {
      const ch = command[i]!
      if (ch === " " || ch === "\t") break
      if (ch === "\n" || ch === "\r" || ch === ";" || ch === "|" || ch === "&" || ch === "(" || ch === ")" || ch === "`" || ch === "<" || ch === ">") {
        return null
      }
      if (ch === "$" && command[i + 1] === "(") return null
      if (ch === "\\") {
        if (i + 1 >= len || command[i + 1] === "\n" || command[i + 1] === "\r") return null
        token += command[i + 1]
        i += 2
        continue
      }
      if (ch === "'") {
        i += 1
        while (i < len && command[i] !== "'") {
          token += command[i]
          i += 1
        }
        if (i >= len) return null
        i += 1
        continue
      }
      if (ch === '"') {
        i += 1
        while (i < len && command[i] !== '"') {
          if (command[i] === "`" || (command[i] === "$" && command[i + 1] === "(")) return null
          if (command[i] === "\\") {
            if (i + 1 >= len) return null
            token += command[i + 1]
            i += 2
            continue
          }
          token += command[i]
          i += 1
        }
        if (i >= len) return null
        i += 1
        continue
      }
      token += ch
      i += 1
    }
    tokens.push(token)
  }
  return tokens
}

// Only unquoted ; and && separate stages. A redirect in setup is fine,
// but the final Git command must write its result directly to the host.
function finalStage(command: string): string | undefined {
  let start = 0
  let quote = ""
  for (let i = 0; i < command.length; i++) {
    const char = command[i]!
    if (char === "\n" || char === "\r") return
    if (char === quote) { quote = ""; continue }
    if (quote === "'") continue
    if (char === "\\") { i++; continue }
    if (char === "`" || char === "$" && command[i+1] === "(") return
    if (quote) continue
    if (char === "'" || char === '"') { quote = char; continue }
    if ("|()#".includes(char)) return
    if (char !== "&" && char !== ";") continue
    if (!command.slice(start,i).trim()) return
    if (char === "&" && command[++i] !== "&") return
    start = i+1
  }
  if (!quote) return command.slice(start)
}

function diffArgs(command: unknown): string[] | undefined {
  if (typeof command !== "string") return
  const stage = finalStage(command)
  if (!stage || stage.includes("$")) return
  const tokens = splitSingleCommand(stage)
  if (!tokens || tokens[0] !== "git") return
  let i = 1
  while (tokens[i] === "-C" || tokens[i] === "-c" || tokens[i] === "--no-pager")
    i += tokens[i] === "--no-pager" ? 1 : 2
  const sub = tokens[i]
  if (sub !== "diff" && sub !== "show") return
  const args = tokens.slice(i+1)
  for (const token of args) {
    if (token === "--") break
    if (sub === "show" && !token.startsWith("-") && token.includes(":")) return
    if (/^--output(?:=|$)/.test(token)) return
  }
  return args
}

export function canTrimDiff(command: unknown): boolean {
  const args = diffArgs(command)
  return !!args && !args.some(arg => /^-(?:[a-zA-Z]*U|-unified|-stat|-name-only|-check)/.test(arg))
}

const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@(.*)$/
const NO_NEWLINE = "\\ No newline at end of file"

// Trust neither the shape nor the advertised lengths. Consume both counts
// before treating ---/+++ as headers again. One pending context row suffices.
export function compactUnifiedDiff(text: string, recover: string): string | undefined {
  const bytes = Buffer.byteLength(text)
  if (bytes <= 2_000 || bytes > MAX_FILE || !text.includes("@@ -")) return
  const lines = text.split("\n")
  const out: string[] = []
  let index = 0
  while (index < lines.length) {
    const line = lines[index++]!
    if (!line.startsWith("@@")) { out.push(line); continue }
    const header = HUNK.exec(line)
    if (!header) return
    let old = Number(header[1])
    let next = Number(header[3])
    const oldLimit = old + Number(header[2] ?? 1)
    const newLimit = next + Number(header[4] ?? 1)
    if (!Number.isSafeInteger(oldLimit) || !Number.isSafeInteger(newLimit)) return
    let oldStart = old
    let newStart = next
    let hunk = -1
    let previousChange = false
    const bodyStart = index
    const outputStart = out.length
    let trailingMarker = false
    const finish = () => {
      if (hunk < 0) return
      out[hunk] = `@@ -${oldStart},${old-oldStart} +${newStart},${next-newStart} @@${header[5]}`
      hunk = -1
    }
    let changes = false
    while (old < oldLimit || next < newLimit) {
      const row = lines[index++]
      if (!row) return
      const c0 = row.charCodeAt(0)
      if (c0 !== 32 && c0 !== 43 && c0 !== 45) return
      const changed = c0 !== 32
      const marker = lines[index] === NO_NEWLINE
      if (marker) index++
      const following = lines[index]?.charCodeAt(0)
      const beforeChange = (old + 1 < oldLimit || next + 1 < newLimit) && (following === 43 || following === 45)
      if (marker && !changed && !previousChange) trailingMarker = true
      if (changed || previousChange || beforeChange) {
        if (hunk < 0) {
          oldStart = old
          newStart = next
          hunk = out.length
          out.push("")
        }
        out.push(row)
        if (marker) out.push(NO_NEWLINE)
      } else finish()
      if (c0 !== 43) old++
      if (c0 !== 45) next++
      if (old > oldLimit || next > newLimit) return
      previousChange = changed
      changes ||= changed
    }
    if (!changes) return
    finish()
    // Never detach a no-newline marker from its row or invent a hunk
    // containing only context. Keep that uncommon hunk intact.
    if (trailingMarker) {
      out.length = outputStart
      out.push(line)
      for (let i = bodyStart; i < index; i++) out.push(lines[i]!)
    }
  }
  const compact = out.join("\n") + `\n[diff context trimmed to -U1; full: ${recover}]`
  const saved = bytes - Buffer.byteLength(compact)
  if (saved >= 400 && saved * 10 >= bytes) return compact
}

const MAX_SUMMARY_FILES = 40
const diffSummary = (full: string): string => {
  const files: { path: string; added: number; removed: number }[] = []
  let current: { path: string; added: number; removed: number } | undefined
  let inHunk = false
  for (const line of full.split("\n")) {
    const header = /^diff --git a\/(.+) b\/(.+)$/.exec(line)
    if (header) {
      current = { path: header[2]!, added: 0, removed: 0 }
      files.push(current)
      inHunk = false
      continue
    }
    if (!current) continue
    if (line.startsWith("@@ ")) {
      inHunk = true
      continue
    }
    if (!inHunk) continue
    if (line.startsWith("+")) current.added += 1
    else if (line.startsWith("-")) current.removed += 1
  }
  if (!files.length) return ""
  const totalAdded = files.reduce((sum, f) => sum + f.added, 0)
  const totalRemoved = files.reduce((sum, f) => sum + f.removed, 0)
  const shown = files.slice(0, MAX_SUMMARY_FILES).map(f => `${f.path} +${f.added} -${f.removed}`)
  const more = files.length > shown.length ? `\n... and ${files.length - shown.length} more files` : ""
  return `[diff summary: ${files.length} file${files.length === 1 ? "" : "s"}, +${totalAdded} -${totalRemoved} (exceeded ${MAX_DIFF}B full diff cap)]\n${shown.join("\n")}${more}`
}

// Numbers, hashes and spacing vary from line to line. The rest is a line's shape.
const HEX = /\b[0-9a-f]{7,}\b/gi
const NUM = /\d+(?:\.\d+)?/g
const MULTI_WS = /  |[^\S ]/
const WS_RUN = /\s+/g
const shape = (line: string): string => {
  const masked = line.replace(HEX, "#").replace(NUM, "#")
  const norm = MULTI_WS.test(masked) ? masked.replace(WS_RUN, " ").trim() : masked.trim()
  return norm.length > 200 ? norm.slice(0, 200) : norm
}

/** The few lines the host's cut hides that differ from the many: "line: text", or nothing worth saying. */
export function hiddenLines(full: string, shown: string, exit?: number): string {
  const lines = full.replace(/\n$/,"").split("\n")
  const visible = shown.replace(/\n$/,"").split("\n")
  // The host keeps the start and the end. Everything between them is what nobody has seen.
  let start = 0
  while (start < lines.length && lines[start] === visible[start]) start++
  let end = lines.length
  for (let i = visible.length-1; end > start && i >= start && lines[end-1] === visible[i]; i--) end--
  if (end-start < 20) return ""
  // PERF: COMP1 — skip blank-line shaping and avoid per-line object arrays in hiddenLines.
  const counts = new Map<string,number>()
  const shapes = new Array<string>(lines.length)
  for (let i = 0; i < lines.length; i++) {
    const text = lines[i]!
    if (!text.trim()) { shapes[i] = ""; continue }
    const key = shape(text)
    shapes[i] = key
    counts.set(key,(counts.get(key) ?? 0)+1)
  }
  let hiddenCount = 0
  const rare: {text: string; at: number}[] = []
  let tooManyRare = false
  for (let i = start; i < end; i++) {
    const key = shapes[i]!
    if (!key) continue
    hiddenCount++
    if (!tooManyRare && counts.get(key)! <= 2) {
      if (rare.length < MAX_LINES) rare.push({text: lines[i]!, at: i + 1})
      else tooManyRare = true
    }
  }
  // Prose and code are all rare lines. Only regular output has exceptions.
  const regular = !tooManyRare && rare.length*20 <= hiddenCount
  let picked: {text: string; at: number}[]
  let totalPicked = 0
  if (regular) {
    picked = rare
    totalPicked = rare.length
  } else if (exit) {
    picked = []
    for (let i = start; i < end; i++) {
      if (!shapes[i]) continue
      const text = lines[i]!
      if (FAILING.test(text)) {
        totalPicked++
        if (picked.length < MAX_LINES) picked.push({text, at: i + 1})
      }
    }
  } else {
    return ""
  }
  if (!totalPicked) return ""
  const rows = picked.map(({text,at}) => `${at}: ${text.trimEnd().slice(0,MAX_CHARS)}`)
  const more = totalPicked > rows.length ? ` (first ${rows.length} of ${totalPicked})` : ""
  return `[hidden lines ${start+1}-${end}: ${regular ? "all alike except" : "failures"}${more}]\n${rows.join("\n")}`
}

type ShellResult = {
  output?: {fullOutputPath?: unknown; output?: unknown}
  metadata?: {exit?: number; truncated?: boolean}
  content?: {text?: unknown}[]
}

const readRegularFile = (file: string, maxBytes: number): { text: string; size: number } | undefined => {
  let fd: number | undefined
  try {
    fd = openSync(file, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
    const stat = fstatSync(fd)
    if (!stat.isFile() || stat.size > maxBytes) return
    return { text: readFileSync(fd, "utf8"), size: stat.size }
  } catch {
    /* Unreadable, missing, or symlinked fullOutputPath: leave truncated result intact. */
    return
  } finally {
    if (fd !== undefined) closeSync(fd)
  }
}

/** Keep the original bytes for the archive even when only -U1 fits the host budget. */
export function prepareDiff(command: unknown, result: unknown) {
  const {output,metadata,content} = (result ?? {}) as ShellResult
  const file = output?.fullOutputPath
  if (metadata?.truncated !== true || typeof file !== "string" || !diffArgs(command) ||
      !Array.isArray(content) || typeof content[0]?.text !== "string") return
  const loaded = readRegularFile(file, MAX_FILE)
  if (!loaded) return
  const {fullOutputPath:_,...rest} = output!
  const render = (text: string): ShellResult => ({
    ...(result as ShellResult), output:{...rest,output:text}, metadata:{...metadata,truncated:false},
    content:[{...content[0],text},...content.slice(1)],
  })
  if (loaded.size <= MAX_DIFF) return {result:render(loaded.text)}
  if (metadata.exit !== 0 || !canTrimDiff(command)) return
  const compact = compactUnifiedDiff(loaded.text,file)
  if (!compact || Buffer.byteLength(compact) > MAX_DIFF) return
  const body = compact.slice(0,-file.length-1)
  return {result:render(compact), original:loaded.text, withReceipt:(receipt:string) => {
    const text = `${body}bin/agent log read ${receipt} --kind record]`
    return Buffer.byteLength(text) <= MAX_DIFF ? text : compact
  }}
}

export function wholeDiff(command: unknown, result: unknown): ShellResult | undefined {
  return prepareDiff(command,result)?.result
}

/** For a cut shell result, read the file the host saved. Any doubt means no note. */
export function hiddenNote(result: unknown, shown: string, command?: unknown): string {
  const {output,metadata,content} = (result ?? {}) as ShellResult
  // The host adds a part of its own for the exit status. The first part is what the command printed.
  const first = Array.isArray(content) ? content[0]?.text : undefined
  const file = output?.fullOutputPath
  if (metadata?.truncated !== true || typeof file !== "string") return ""
  const loaded = readRegularFile(file, MAX_FILE)
  if (!loaded) return ""
  if (loaded.size > MAX_DIFF && (command === undefined ? /^diff --git /m.test(loaded.text) : !!diffArgs(command))) {
    const summary = diffSummary(loaded.text)
    if (summary) return summary
  }
  return hiddenLines(loaded.text,typeof first === "string" ? first : shown,metadata.exit)
}
