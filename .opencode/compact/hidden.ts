import { readFileSync, statSync } from "node:fs"

const MAX_FILE = 8*1024*1024
const MAX_LINES = 8
const MAX_CHARS = 160
const MAX_DIFF = 20_000
const DIFF = /(?:^|[\n;&|(])[ \t]*git(?:[ \t]+-[Cc][ \t]+\S+)*[ \t]+(?:diff|show)\b/
const FAILING = /\b(?:error|fail(?:ed|ure)?|panic(?:ked)?|exception|traceback|fatal)\b|\b[A-Z]\w*Error\b/i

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
  for (const line of lines) {
    const key = shape(line)
    counts.set(key,(counts.get(key) ?? 0)+1)
  }
  const hidden = lines.slice(start,end).map((text,i) => ({text,at:start+i+1})).filter(row => row.text.trim())
  const rare = hidden.filter(row => counts.get(shape(row.text))! <= 2)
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

/**
 * A cut diff, whole, if it has at most 20,000 bytes: 16,000 and room for the message and the list of files.
 * Undefined: leave the result alone.
 * Reviewers mostly fetched what the cut had hidden one step later, or never saw some changed lines.
 */
export function wholeDiff(command: unknown, result: unknown): ShellResult | undefined {
  const {output,metadata,content} = (result ?? {}) as ShellResult
  const file = output?.fullOutputPath
  if (typeof command !== "string" || !DIFF.test(command) || metadata?.truncated !== true || typeof file !== "string" ||
      !Array.isArray(content) || typeof content[0]?.text !== "string") return
  try {
    const stat = statSync(file)
    if (!stat.isFile() || stat.size > MAX_DIFF) return
    const text = readFileSync(file,"utf8")
    const {fullOutputPath:_,...rest} = output!
    return {...(result as ShellResult),output:{...rest,output:text},metadata:{...metadata,truncated:false},
      content:[{...content[0],text},...content.slice(1)]}
  } catch {
    return
  }
}

/** For a cut shell result, read the file the host saved. Any doubt means no note. */
export function hiddenNote(result: unknown, shown: string): string {
  const {output,metadata,content} = (result ?? {}) as ShellResult
  // The host adds a part of its own for the exit status. The first part is what the command printed.
  const first = Array.isArray(content) ? content[0]?.text : undefined
  const file = output?.fullOutputPath
  if (metadata?.truncated !== true || typeof file !== "string") return ""
  try {
    const stat = statSync(file)
    return stat.isFile() && stat.size <= MAX_FILE ? hiddenLines(readFileSync(file,"utf8"),typeof first === "string" ? first : shown,metadata.exit) : ""
  } catch {
    return ""
  }
}
