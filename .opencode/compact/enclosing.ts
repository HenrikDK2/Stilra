import { readFileSync, statSync } from "node:fs"
import path from "node:path"

const MAX_HITS = 30
const MAX_FILES = 8
const MAX_FILE = 2*1024*1024
const MAX_NOTE = 700
const CODE = /\.(?:py|pyi|js|jsx|mjs|cjs|ts|tsx|mts|cts|rs|go|java|kt|cs|rb|php|swift|scala|dart)$/
const SEARCH = /(?:^|[\s;&|(])(?:grep|rg)\s|bin\/agent'? find\s/

const MODIFIER = String.raw`(?:(?:export|default|declare|abstract|async|public|private|protected|internal|static|final|override|virtual|sealed|partial|open|data|inline|operator|suspend|mutating|fileprivate|readonly|pub(?:\([^)]*\))?|const|unsafe|extern(?: "[^"]*")?)\s+)*`
const NAMED = new RegExp(`^${MODIFIER}(?:def|class|function\\*?|func|fun|fn|interface|trait|struct|enum|module|mod|namespace|object)\\s+(?:self\\.)?([\\w$]+[?!]?)`)
const RECEIVER = /^func\s+\(\s*(?:\w+\s+)?\*?(\w+)[^)]*\)\s*(\w+)/
const GO_TYPE = /^type\s+(\w+)(?:\[[^\]]*\])?\s+(?:struct|interface)\b/
const IMPL = /^(?:unsafe\s+)?impl\b(?:<[^{]*?>)?\s+(?:[^{]*\sfor\s+)?&?(?:\w+::)*(\w+)/
const ARROW = /^(?:export\s+)?(?:default\s+)?(?:const|let|var)\s+([\w$]+)[^=]*=\s*(?:async\s*)?(?:function\b|\([^)]*\)[^=]*=>|\($|[\w$]+\s*=>)/
const METHOD = new RegExp(`^${MODIFIER}(?:(?:get|set|readonly)\\s+)?(?:[\\w$.?]+(?:<[^()]*>)?[\\w$<>\\[\\],.?]*\\s+)?([#\\w$]+)\\s*(?:<[^(]*>)?\\((?!\\s*\\*)[^"'\`]*$`)
const NOT_METHOD = /^(?:if|for|foreach|while|switch|catch|return|with|using|lock|do|else|try|new|await|yield|throw|match|loop|unless|until)\b/
const TRAILING_COMMENT = /\{\s*(?:\/\/.*|\/\*.*\*\/)$/
const END_DEF = /[{(,]$/
const SKIP_LINE = /^(?:[)\]}#*]|\/[/*])/
const CLASS_LIKE = /\b(?:class|interface|enum|object|struct|record|trait|extension)\b/

type Owner = { name: string; member: boolean }

const indentOf = (line: string): number => {
  let n = 0
  const len = line.length
  while (n < len) {
    const c = line.charCodeAt(n)
    if (c === 32 || c === 9 || c === 13 || c === 12 || c === 11 || c === 160) n++
    else if (c > 127 && line[n]!.trim() === "") n++
    else break
  }
  return n
}

function definition(line: string): Owner | undefined {
  // Minified code. No definition worth naming is this long.
  if (line.length > 500) return
  const text = line.includes("{") ? line.replace(TRAILING_COMMENT,"{") : line
  const receiver = RECEIVER.exec(text)
  if (receiver) return {name:`${receiver[1]}.${receiver[2]}`,member:false}
  const found = NAMED.exec(text) ?? GO_TYPE.exec(text) ?? IMPL.exec(text) ?? ARROW.exec(text)
  if (found) return {name:found[1]!,member:false}
  if (NOT_METHOD.test(text) || !END_DEF.test(text)) return
  const method = METHOD.exec(text)
  return method ? {name:method[1]!,member:true} : undefined
}

/** The names around a line, outermost first, read from indentation alone. Undefined at the top level. */
export function enclosing(lines: readonly string[], index: number): string | undefined {
  const line = lines[index]
  if (!line) return
  const startMargin = indentOf(line)
  if (startMargin === line.length) return
  const names: string[] = []
  let margin = startMargin
  let pending: string | undefined
  // A "{" on its own line belongs to the definition above it, at the same margin.
  let below = false
  for (let i = index-1; i >= 0 && (margin > 0 || below); i--) {
    const raw = lines[i]!
    const curIndent = indentOf(raw)
    if (curIndent === raw.length) continue
    if (curIndent >= margin && !(below && curIndent === margin)) continue
    const text = raw.slice(curIndent).trimEnd()
    // Closing brackets belong to a signature or block above. Comments may sit anywhere.
    if (SKIP_LINE.test(text)) continue
    const owner = definition(below ? text+" {" : text)
    margin = curIndent
    if (text === "{") {
      below = true
      continue
    }
    below = false
    // "name(...) {" is a method only directly inside a class; elsewhere it is a call.
    if (pending && owner && !owner.member && CLASS_LIKE.test(text)) names.unshift(pending)
    pending = owner?.member ? owner.name : undefined
    if (owner && !owner.member) names.unshift(owner.name)
  }
  return names.length ? names.join(".") : undefined
}

type Hit = { file: string; line: number; text: string }

function parse(command: string, output: string): Hit[] | undefined {
  const hits: Hit[] = []
  const seen = new Set<string>()
  let file = ""
  const named = command.match(/[\w@./+-]+\.\w+/g)?.filter(word => CODE.test(word)) ?? []
  const only = new Set(named).size === 1 ? named[0]! : ""
  for (const row of output.split("\n")) {
    const header = /^@ (\S+)$/.exec(row)
    if (header) {
      file = header[1]!
      continue
    }
    const long = /^([^\s:]+):(\d+):(.*)$/.exec(row)
    const short = long ? null : /^(\d+):(.*)$/.exec(row)
    const hit = long && !/^\d+$/.test(long[1]!) ? {file:long[1]!,line:+long[2]!,text:long[3]!}
      : short && (file || only) ? {file:file || only,line:+short[1]!,text:short[2]!} : undefined
    if (!hit || !CODE.test(hit.file)) continue
    // Two searches in one command often find the same lines, as "./a.py" and "a.py".
    hit.file = path.normalize(hit.file)
    const key = `${hit.file}:${hit.line}`
    if (!seen.has(key)) hits.push(hit)
    seen.add(key)
    if (hits.length > MAX_HITS) return
  }
  return hits
}

/** Which function each search hit is in, so that nobody has to look it up. Only lines that match the file count. */
export function enclosingNote(root: string, command: unknown, output: string): string {
  if (typeof command !== "string" || !SEARCH.test(command)) return ""
  const hits = parse(command,output)
  if (!hits?.length || new Set(hits.map(hit => hit.file)).size > MAX_FILES) return ""
  const files = new Map<string,string[]>()
  const found = new Map<string,Map<string,number[]>>()
  for (const {file,line,text} of hits) {
    let lines = files.get(file)
    if (!lines) {
      try {
        const full = path.resolve(root,file)
        const stat = statSync(full)
        lines = stat.isFile() && stat.size <= MAX_FILE ? readFileSync(full,"utf8").split(/\r?\n/) : []
      } catch {
        lines = []
      }
      files.set(file,lines)
    }
    if (lines[line-1]?.trim() !== text.trim()) continue
    const name = enclosing(lines,line-1)
    if (!name) continue
    const names = found.get(file) ?? new Map<string,number[]>()
    names.set(name,[...(names.get(name) ?? []),line])
    found.set(file,names)
  }
  if (!found.size) return ""
  const note = `Enclosing definitions, read from these files:\n${Array.from(found,([file,names]) =>
    `${file}: ${Array.from(names,([name,at]) => `${at.join(",")} in ${name}`).join("; ")}`).join("\n")}`
  return note.length <= MAX_NOTE ? note : ""
}
