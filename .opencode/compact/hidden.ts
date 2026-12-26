import { closeSync, constants, fstatSync, openSync, readFileSync } from "node:fs"

const MAX_FILE = 8*1024*1024
const MAX_LINES = 8
const MAX_CHARS = 160
const MAX_DIFF = 20_000
const FAILING = /\b(?:error|fail(?:ed|ure)?|panic(?:ked)?|exception|traceback|fatal)\b|\b[A-Z]\w*Error\b/i

const splitSingleCommand = (command: string): string[] | null => {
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

const isDiffCommand = (command: unknown): boolean => {
  if (typeof command !== "string") return false
  const tokens = splitSingleCommand(command)
  if (!tokens || tokens[0] !== "git") return false
  let i = 1
  while (i < tokens.length) {
    const token = tokens[i]!
    if (token === "-C" || token === "-c") {
      if (i + 1 >= tokens.length) return false
      i += 2
      continue
    }
    if (token === "--no-pager") {
      i += 1
      continue
    }
    break
  }
  const sub = tokens[i]
  if (sub === "diff") return true
  if (sub !== "show") return false
  for (let j = i + 1; j < tokens.length; j += 1) {
    const token = tokens[j]!
    if (token === "--") break
    if (token.startsWith("-")) continue
    if (token.includes(":")) return false
  }
  return true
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
const shape = (line: string): string =>
  line.replace(/\b[0-9a-f]{7,}\b/gi,"#").replace(/\d+(?:\.\d+)?/g,"#").replace(/\s+/g," ").trim().slice(0,200)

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
  const counts = new Map<string,number>()
  const shapes = new Array<string>(lines.length)
  for (let i = 0; i < lines.length; i++) {
    const key = shape(lines[i]!)
    shapes[i] = key
    counts.set(key,(counts.get(key) ?? 0)+1)
  }
  const hidden = lines.slice(start,end).map((text,i) => ({text,at:start+i+1,key:shapes[start+i]!})).filter(row => row.text.trim())
  const rare = hidden.filter(row => counts.get(row.key)! <= 2)
  // Prose and code are all rare lines. Only regular output has exceptions.
  const regular = rare.length <= MAX_LINES && rare.length*20 <= hidden.length
  const picked = regular ? rare : exit ? hidden.filter(row => FAILING.test(row.text)) : []
  if (!picked.length) return ""
  const rows = picked.slice(0,MAX_LINES).map(({text,at}) => `${at}: ${text.trimEnd().slice(0,MAX_CHARS)}`)
  const more = picked.length > rows.length ? ` (first ${rows.length} of ${picked.length})` : ""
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

/**
 * A cut diff, whole, if it has at most 20,000 bytes: 16,000 and room for the message and the list of files.
 * Undefined: leave the result alone.
 * Reviewers mostly fetched what the cut had hidden one step later, or never saw some changed lines.
 */
export function wholeDiff(command: unknown, result: unknown): ShellResult | undefined {
  const {output,metadata,content} = (result ?? {}) as ShellResult
  const file = output?.fullOutputPath
  if (!isDiffCommand(command) || metadata?.truncated !== true || typeof file !== "string" ||
      !Array.isArray(content) || typeof content[0]?.text !== "string") return
  const loaded = readRegularFile(file, MAX_DIFF)
  if (!loaded) return
  const {fullOutputPath:_,...rest} = output!
  return {...(result as ShellResult),output:{...rest,output:loaded.text},metadata:{...metadata,truncated:false},
    content:[{...content[0],text:loaded.text},...content.slice(1)]}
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
  if (loaded.size > MAX_DIFF && (command === undefined ? /^diff --git /m.test(loaded.text) : isDiffCommand(command))) {
    const summary = diffSummary(loaded.text)
    if (summary) return summary
  }
  return hiddenLines(loaded.text,typeof first === "string" ? first : shown,metadata.exit)
}
