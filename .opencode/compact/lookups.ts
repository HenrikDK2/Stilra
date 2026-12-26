// A lookup written with grep, sed, cat or the like runs through bin/agent in the same call. Its program,
// arguments and the shell around it stay as written, so its meaning does too. Where the guard refuses a
// lookup, the refusal holds the whole command to send instead.
import { execFileSync } from "node:child_process"
import { closeSync, existsSync, openSync, readFileSync, readSync, realpathSync, statSync } from "node:fs"
import { homedir } from "node:os"
import path from "node:path"
import { checkInspection, checkShellCommand, grepOperands, isBounded, startsMore, type Command, type Scan, type Word } from "./shell-guard.ts"

export type Lookups = {
  command: string
  /** What ran, as "read a.rs 1-20". */
  ran: string[]
  /** The rewritten commands as written, each of which needs the permission it would need alone. */
  written: string[]
  /** Lookups the agent put to bin/agent itself, ones rewritten here, and ones left as written. */
  asked: number
  rewritten: number
  left: number
}
export type Where = {root: string; cwd?: string; agent?: string}

const SEARCHES = new Set(["grep", "egrep", "fgrep", "rg", "git grep", "find"])
const READERS = new Set(["cat", "head", "tail", "nl", "sed"])
const RANGE = /^(?:(?:\d+|\$)(?:,(?:\d+|\$|\+\d+))?p|\d+q)$/
const AWK_RANGE = /^NR\s*(<=|<|>=|>|==)\s*(\d+)(?:\s*&&\s*NR\s*(<=|<)\s*(\d+))?(?:\s*\{\s*print(?:\s+\$0)?\s*\})?$/
const PLAIN = /^[\w.\/@+,=:-]+$/

const quote = (text: string): string => PLAIN.test(text) ? text : `'${text.replaceAll("'", `'\\''`)}'`
const texts = (words: readonly Word[]): string[] => words.map(word => word.text)
const piped = (command: Command): boolean => command.sep === "|" || command.sep === "|&"
const output = (command: Command) => command.redirects.filter(r => r.op === ">" && ["", "1", "&"].includes(r.fd) && !r.target.startsWith("&"))
const lastEnd = (command: Command): number => command.words.at(-1)?.to ?? command.after

const scanOf = (command: string): Scan => {
  const found: Scan = {commands: [], grouped: false, opaque: false}
  checkShellCommand(command, false, undefined, undefined, found)
  return found
}

const real = (file: string): string => {
  try { return realpathSync(file) } catch {
    const up = path.dirname(file)
    return up === file ? file : path.join(real(up), path.basename(file))
  }
}
const under = (file: string, dir: string): boolean => file === dir || file.startsWith(dir + path.sep)

/** The Git folder shared by a checkout and its worktrees. */
const repository = (dir: string): string | null => {
  for (let at = dir; ; at = path.dirname(at)) {
    const git = path.join(at, ".git")
    try {
      if (statSync(git).isDirectory()) return real(git)
      const link = /^gitdir: (.+)$/m.exec(readFileSync(git, "utf8"))?.[1]
      if (link) return real(path.resolve(at, link).replace(/\/worktrees\/[^/]+$/, ""))
    } catch { /* No checkout here: look above. */ }
    if (at === path.dirname(at)) return null
  }
}

type Context = {text: string; root: string; base: string; home: string | null; vars: Map<string, string>; repoCache: Map<string, string | null>}

const contextOf = (text: string, {root, cwd = root}: Where): Context => {
  const vars = new Map<string, string>([["HOME", homedir()], ["TMPDIR", "/tmp"]])
  if (text.includes("=")) {
    for (const [, name, value] of text.matchAll(/(?<=^|[\n;]|&&)[ \t]*([A-Za-z_]\w*)=([\w./@+~-]+)(?=[ \t]*(?:[\n;]|&&|$))/g)) vars.set(name, value)
  }
  const realRoot = real(root)
  const home = repository(realRoot)
  return {text, root: realRoot, base: cwd, home, vars, repoCache: new Map([[realRoot, home]])}
}

/** Whether a file operand lies in the checkout or its worktrees. An unknown variable counts as inside. */
const inside = (context: Context, dir: string, operand: string): boolean => {
  let name = operand.includes("$")
    ? operand.replace(/^\$\{?([A-Za-z_]\w*)\}?(?=\/|$)/, (all, key: string) => context.vars.get(key) ?? all)
    : operand
  if (name.startsWith("$")) return true
  if (name === "~" || name.startsWith("~/")) name = homedir() + name.slice(1)
  const parts = name.split("/")
  const glob = parts.findIndex(part => /[*?[{$]/.test(part))
  if (glob >= 0) name = parts.slice(0, glob).join("/") || (name.startsWith("/") ? "/" : ".")
  const file = real(path.resolve(context.base, dir, name))
  if (under(file, context.root)) return true
  if (!context.home || /^\/(?:dev|proc|sys|nix)(?:\/|$)/.test(file)) return false
  const cached = context.repoCache.get(file)
  if (cached !== undefined) return cached === context.home
  const repo = repository(file)
  context.repoCache.set(file, repo)
  return repo === context.home
}
const anyInside = (context: Context, dir: string, files: readonly string[]): boolean => files.some(file => inside(context, dir, file))

type Search = {dir: string; files: string[]; quiet: boolean; binary: boolean; filter: boolean}

const RG_VALUE = /^(?:--(?:glob|iglob|type|type-not|type-add|type-clear|after-context|before-context|context|max-count|regexp|file|max-depth|maxdepth|max-columns|replace|encoding|sort|sortr|color|colors|threads|max-filesize|context-separator|field-match-separator|field-context-separator|path-separator|engine|ignore-file|dfa-size-limit|regex-size-limit)|-[a-zA-Z0-9]*[gtTABCmefdMrEj])$/
const FIND_VALUE = new Set(["-name", "-iname", "-path", "-ipath", "-wholename", "-regex", "-iregex", "-type", "-maxdepth", "-mindepth", "-newer", "-size", "-mtime", "-mmin", "-regextype", "-user", "-perm"])
const FIND_ALONE = new Set(["-not", "!", "-o", "-or", "-a", "-and", "(", ")", "-prune", "-print", "-print0", "-empty", "-follow", "-xdev"])

/** What a search reads. null: not a lookup of files, such as a list of types or a pinned revision. */
const searchOf = (context: Context, command: Command): Search | null => {
  const words = texts(command.words)
  const end = words.indexOf("--")
  const flags = (end < 0 ? words : words.slice(0, end)).filter(word => word.startsWith("-") && word.length > 1)
  const has = (pattern: RegExp): boolean => flags.some(flag => pattern.test(flag))
  const dir = command.dir ?? ""
  const quiet = has(/^-[a-zA-Z]*q|^--(?:quiet|silent)$/)
  const result = (files: string[], binary: boolean, from = dir): Search => {
    const filter = !files.length && command.fed
    return {dir: from, files: files.length ? files : ["."], quiet, binary, filter}
  }
  if (command.name === "find") {
    let i = 0
    while (/^-[HLP]$/.test(words[i] ?? "")) i += 1
    const starts: string[] = []
    while (i < words.length && !/^(?:-|\(|!)/.test(words[i]!)) starts.push(words[i++]!)
    let named = false
    for (; i < words.length; i += 1) {
      const word = words[i]!
      if (FIND_VALUE.has(word)) { named ||= /name|path|regex|type/.test(word); i += 1 }
      else if (!FIND_ALONE.has(word)) return null
    }
    return named ? {dir, files: starts.length ? starts : ["."], quiet: false, binary: words.includes("-print0"), filter: false} : null
  }
  if (command.name === "rg") {
    if (words.some(word => word === "--type-list" || word === "--version" || word === "--help")) return null
    const rest: string[] = []
    let given = words.includes("--files")
    for (let i = 0; i < words.length; i += 1) {
      const word = words[i]!
      if (word === "--") { rest.push(...words.slice(i + 1)); break }
      if (/^--(?:regexp|file)(?:=|$)|^-[a-zA-Z]*[ef]/.test(word)) given = true
      if (RG_VALUE.test(word)) i += 1
      else if (!word.startsWith("-") || word === "-") rest.push(word)
    }
    return result(given ? rest : rest.slice(1), has(/^-[a-zA-Z]*0|^--null/))
  }
  if (command.name === "git grep") {
    if (words.includes("--cached")) return null
    let from = dir
    for (const [, folder] of command.globals.matchAll(/(?:^|\s)-C\s+('[^']*'|"[^"]*"|\S+)/g)) from = path.join(from, folder!.replace(/^['"]|['"]$/g, ""))
    const before = end < 0 ? words : words.slice(0, end)
    const rest: string[] = []
    let given = false
    for (let i = 0; i < before.length; i += 1) {
      const word = before[i]!
      if (/^-[a-zA-Z]*[ef]/.test(word)) given = true
      if (/^(?:-[a-zA-Z]*[efABCm]|--(?:max-depth|threads|max-count|after-context|before-context|context))$/.test(word)) i += 1
      else if (!word.startsWith("-") && word !== "(" && word !== ")") rest.push(word)
    }
    const paths = given ? rest : rest.slice(1)
    // A word before "--" that is no file names a revision: pinned review, which stays Git's own.
    if (paths.some(name => !/[*?[]/.test(name) && !name.startsWith(":") && !existsSync(path.resolve(context.base, from, name)))) return null
    if (end >= 0) paths.push(...words.slice(end + 1))
    const real = paths.filter(name => !name.startsWith(":"))
    return {dir: from, files: real.length ? real : ["."], quiet, binary: has(/^-[a-zA-Z]*z|^--null/), filter: false}
  }
  let files = grepOperands(words)
  if (!files.length && has(/^-[a-zA-Z]*[rR]|^--(?:recursive|dereference-recursive)/)) files = ["."]
  if (!files.length && !command.fed) return null
  return result(files, has(/^-[a-zA-Z]*[zZ]|^--null/))
}

/** The files a reader prints. null: not a read, such as sed with another script. */
const filesOf = (command: Command): Word[] | null => {
  const {name, words} = command
  const files: Word[] = []
  const scripts: string[] = []
  let quiet = false
  let options = true
  const valued = name === "nl" ? /^-[bdfhilnsvw]$/ : name === "head" || name === "tail" ? /^(?:-[ncs]|--(?:lines|bytes|pid|sleep-interval))$/ : null
  for (let i = 0; i < words.length; i += 1) {
    const text = words[i]!.text
    if (options && text === "--") options = false
    else if (options && text.startsWith("-") && text.length > 1) {
      if (name === "sed") {
        if (/^(?:-n|-nE|-En|--quiet|--silent)$/.test(text)) quiet = true
        else if (text === "-e") scripts.push(words[++i]?.text ?? "")
        else if (!/^-[Ersu]$/.test(text)) return null
      } else if (valued?.test(text)) i += 1
    } else if (name === "sed" && !scripts.length) scripts.push(text)
    else files.push(words[i]!)
  }
  if (name !== "sed") return files
  return quiet && scripts.length && scripts.every(script => script.split(";").every(part => !part.trim() || RANGE.test(part.trim()))) ? files : null
}

const textFile = (file: string): boolean => {
  try {
    if (!statSync(file).isFile()) return false
    const head = Buffer.alloc(32768)
    const handle = openSync(file, "r")
    try {
      const size = readSync(handle, head, 0, head.length, 0)
      return size > 0 && !head.subarray(0, size).includes(0)
    } finally {
      closeSync(handle)
    }
  } catch { return false }
}

/** The line range that an awk program such as "NR>=10 && NR<=20" prints, as sed writes it. */
const awkRange = (program: string): string | null => {
  const [, op, first, second, last] = AWK_RANGE.exec(program.trim()) ?? []
  const n = Number(first)
  if (!op || second && !op.startsWith(">")) return null
  const from = op === ">=" || op === "==" ? n : op === ">" ? n + 1 : 1
  const to = second ? Number(last) - (second === "<" ? 1 : 0) : op === "<=" || op === "==" ? n : op === "<" ? n - 1 : "$"
  return from >= 1 && (to === "$" || to >= from) ? `${from},${to}p` : null
}

/** "cat F | head", "cat F | grep x" and the like read one file: the line range or the search can name it. */
const absorbed = (context: Context, from: Command, files: Word[], next: Command): {sub: string; extra: string; script?: string} | null => {
  const [file] = files
  if (files.length !== 1 || !file || /[$`*?[{~]/.test(file.text) || context.text.slice(file.from, file.to).includes("$(")) return null
  if (from.redirects.length || piped(next) || next.xargs || next.sudo || output(next).length || next.redirects.some(r => r.op === "<")) return null
  const before = texts(from.words).filter(word => word !== file.text && word !== "--").join(" ")
  const numbered = from.name === "cat" ? before === "-n" : before === "-ba" || before === "-b a"
  if (!(from.name === "cat" && !before) && !(numbered && (from.name === "cat" || from.name === "nl"))) return null
  if (!textFile(path.resolve(context.base, from.dir ?? "", file.text))) return null
  const words = texts(next.words)
  const raw = context.text.slice(file.from, file.to)
  if (next.name === "head" || next.name === "tail") {
    const counts = words.every((word, i) => /^(?:-\d+|-[nc]\+?\d+|--(?:lines|bytes)=\+?\d+|-[nc])$/.test(word) || /^\+?\d+$/.test(word) && /^-[nc]$/.test(words[i - 1] ?? ""))
    return counts ? {sub: "read", extra: raw} : null
  }
  if (next.name === "awk") {
    const range = words.length === 1 ? awkRange(words[0]!) : null
    return range ? {sub: "read", extra: raw, script: range} : null
  }
  if (next.name === "sed") return filesOf(next)?.length === 0 ? {sub: "read", extra: raw} : null
  if (from.name !== "cat" || before) return null
  const safe = next.name === "rg" ? /^(?:-[niFwoxvcP]+|-[ABCm]\d*)$/ : next.name === "grep" || next.name === "egrep" || next.name === "fgrep" ? /^(?:-[niEFPwoxvc]+|-[ABCm]\d*)$/ : null
  if (!safe) return null
  let patterns = 0
  let given = false
  for (let i = 0; i < words.length; i += 1) {
    const word = words[i]!
    if (word === "-e") { given = true; i += 1 }
    else if (safe.test(word)) { if (/^-[ABCm]$/.test(word)) i += 1 }
    else if (word.startsWith("-")) return null
    else patterns += 1
  }
  return patterns === (given ? 0 : 1) ? {sub: "find", extra: raw} : null
}

/** "read F 10-20" for the plain forms, which says more than the command it replaces. */
const shortRead = (text: string, command: Command, files: readonly Word[]): string | null => {
  if (files.length !== 1) return null
  const [file] = files
  const rest = texts(command.words).filter(word => word !== file!.text).join(" ")
  const name = text.slice(file!.from, file!.to)
  if (command.name === "cat" && !rest) return `read ${name}`
  const range = command.name === "sed" && /^-n (\d+),(\d+)p$/.exec(rest)
  if (range) return `read ${name} ${range[1]}-${range[2]}`
  const first = command.name === "head" && /^(?:-n ?)?-?(\d+)$/.exec(rest)
  return first ? `read ${name} 1-${first[1]}` : null
}

type Edit = {from: number; to: number; text: string}
const apply = (text: string, edits: Edit[]): string =>
  [...edits].sort((a, b) => b.from - a.from).reduce((out, {from, to, text}) => out.slice(0, from) + text + out.slice(to), text)

const agentFor = (context: Context, {root, cwd = root, agent}: Where, dir: string | null): string =>
  !agent && cwd === root && dir === "" && !/\b(?:cd|pushd|popd)\b/.test(context.text) ? "bin/agent" : quote(agent ?? path.join(root, "bin/agent"))

function rewriteWith(command: string, where: Where, replaced: Map<number, Edit>, scan: Scan, context: Context): Lookups {
  const result: Lookups = {command, ran: [], written: [], asked: 0, rewritten: 0, left: 0}
  const edits: Edit[] = [...replaced.values()]
  const done = new Set<Command>()
  const add = (target: Command, sub: string, whole: boolean, ran: string, written: string): void => {
    edits.push({from: target.at, to: target.after,
      text: `${agentFor(context, where, target.dir)} ${sub} --as=${command.slice(target.at, target.after)}${whole ? " --whole" : ""}`})
    result.ran.push(ran)
    result.written.push(written)
    result.rewritten += 1
  }
  const plain = (target: Command, sub: string): string => `${sub} --as=${command.slice(target.at, lastEnd(target))}`
  for (const [i, lookup] of scan.commands.entries()) {
    const {name} = lookup
    if (name === "agent") {
      if (/^(?:read|find|outline|around)$/.test(lookup.words[0]?.text ?? "")) result.asked += 1
      continue
    }
    if (done.has(lookup) || replaced.has(lookup.at)) continue
    const written = command.slice(lookup.at, lastEnd(lookup))
    const blocked = lookup.xargs || lookup.sudo || lookup.dir === null || lookup.sep === "&" || scan.opaque
    if (SEARCHES.has(name)) {
      const search = startsMore(name, texts(lookup.words)) ? null : searchOf(context, lookup)
      if (!search || search.filter || !anyInside(context, search.dir, search.files)) continue
      if (output(lookup).length || search.quiet) continue
      if (blocked) result.left += 1
      else add(lookup, "find", piped(lookup) || scan.grouped || search.binary, plain(lookup, "find"), written)
      continue
    }
    if (!READERS.has(name) || startsMore(name, texts(lookup.words))) continue
    const files = filesOf(lookup)
    if (!files?.length || lookup.fed || !anyInside(context, lookup.dir ?? "", texts(files)) || output(lookup).length) continue
    if (blocked || scan.grouped) { result.left += 1; continue }
    const read = shortRead(command, lookup, files) ?? plain(lookup, "read")
    if (!piped(lookup)) { add(lookup, "read", false, read, written); continue }
    const next = scan.commands[i + 1]
    const follows = next && lookup.sep === "|" && next.stage === lookup.end + 1 && !replaced.has(next.at)
    const nextPrefix = follows ? command.slice(next.stage, next.at).trim() : ""
    const into = follows && !nextPrefix ? absorbed(context, lookup, files, next) : null
    if (next && into?.script) {
      done.add(next)
      const [first, last] = into.script.slice(0, -1).split(",")
      const ran = `read ${into.extra} ${first}-${last === "$" ? "" : last}`
      edits.push({from: lookup.at, to: lastEnd(next), text: `${agentFor(context, where, lookup.dir)} read --as=sed -n '${into.script}' ${into.extra}`})
      result.ran.push(ran)
      result.written.push(command.slice(lookup.at, lastEnd(next)))
      result.rewritten += 1
    } else if (next && into) {
      done.add(next)
      // The first stage goes, and the second names the file it read.
      edits.push({from: lookup.at, to: next.at, text: ""}, {from: lastEnd(next), to: lastEnd(next), text: ` ${into.extra}`})
      add(next, into.sub, false, `${into.sub} --as=${command.slice(next.at, lastEnd(next))} ${into.extra}`,
        command.slice(lookup.at, lastEnd(next)))
    } else if (follows && name === "sed" && files.length === 1 && next.name === "head" && !piped(next) && filesOf(next)?.length === 0) {
      add(lookup, "read", false, read, written)
    } else result.left += 1
  }
  result.command = apply(command, edits)
  return result
}

/** The command with its lookups going through bin/agent. "replaced" holds commands the caller has rewritten. */
export function rewriteLookups(command: string, where: Where, replaced: Map<number, Edit> = new Map()): Lookups {
  const scan = scanOf(command)
  const context = contextOf(command, where)
  return rewriteWith(command, where, replaced, scan, context)
}

/** The note on a result: which commands ran. */
export const lookupNote = (ran: readonly string[]): string => {
  const all = `bin/agent ran: ${ran.join(" · ")}`.replace(/\s+/g, " ")
  return all.length > 200 ? `${all.slice(0, 196)} ...` : all
}

const inCheckout = "git ls-files -co --exclude-standard"

/** A recursive grep from the top, as the same search of the files of the project. */
const gitGrep = (context: Context, lookup: Command, agent: string): string | null => {
  const raw = (word: Word): string => context.text.slice(word.from, word.to)
  const {words} = lookup
  const flags: string[] = lookup.name === "egrep" ? ["-E"] : lookup.name === "fgrep" ? ["-F"] : []
  const patterns: string[] = []
  const includeRaw: string[] = []
  const exclude: string[] = []
  const rest: Word[] = []
  for (let i = 0; i < words.length; i += 1) {
    const {text} = words[i]!
    const long = /^--(include|exclude|exclude-dir)(?:=(.*))?$/.exec(text)
    if (long) {
      const value = long[2] ?? words[++i]?.text ?? ""
      if (long[1] === "include") includeRaw.push(value)
      else exclude.push(quote(long[1] === "exclude" ? `:(exclude,glob)**/${value}` : `:(exclude,glob)**/${value}/**`))
    } else if (text === "-e" && words[i + 1]) patterns.push(raw(words[++i]!))
    else if (/^-[ABCm]$/.test(text) && words[i + 1]) flags.push(text, raw(words[++i]!))
    else if (/^-[ABCm]\d+$/.test(text)) flags.push(text)
    else if (/^--color(?:=\w+)?$/.test(text)) continue
    else if (/^-[a-zA-Z]+$/.test(text)) {
      if (/[^nrRiwlLcEFPohHvxsqIaz]/.test(text.slice(1))) return null
      const kept = text.slice(1).replace(/[rRs]/g, "")
      if (kept) flags.push(`-${kept}`)
    } else if (text.startsWith("-") && text !== "--") return null
    else if (text !== "--") rest.push(words[i]!)
  }
  if (!patterns.length) {
    const first = rest.shift()
    if (!first) return null
    patterns.push(raw(first))
  }
  const dir = lookup.dir ?? ""
  if (rest.some(word => !inside(context, dir, word.text))) return null
  const folderWords = rest.filter(word => !/^(?:\.\/?|\*)$/.test(word.text))
  const include = includeRaw.length
    ? folderWords.length
      ? folderWords.flatMap(w => {
          const prefix = w.text.replace(/^\.\//, "").replace(/\/+$/, "")
          return includeRaw.map(value => quote(`:(glob)${prefix}/**/${value}`))
        })
      : includeRaw.map(value => quote(`:(glob)**/${value}`))
    : folderWords.map(raw)
  const paths = [...include, ...exclude]
  return [agent, "find --as=git grep --untracked", ...flags, ...patterns.map(p => `-e ${p}`), ...paths.length ? ["--", ...paths] : []].join(" ")
}

/** find by name from the top, as a list of the project's files. */
const listNames = (context: Context, lookup: Command): string | null => {
  const words = texts(lookup.words)
  const starts: string[] = []
  let i = 0
  while (i < words.length && !/^(?:-|\(|!)/.test(words[i]!)) starts.push(words[i++]!)
  // Git lists nothing in a folder it ignores, and a start that lies in one is left to find itself.
  if (starts.some(start => !/^\.?\/?$/.test(start))) return null
  const names: {glob: string; value: string}[] = []
  const exclude: string[] = []
  for (; i < words.length; i += 1) {
    const word = words[i]!
    if (word === "-name" || word === "-iname") names.push({glob: word === "-name" ? "glob" : "glob,icase", value: words[++i] ?? ""})
    else if (word === "-type" && words[i + 1] === "f") i += 1
    else if (word === "-path" && words[i + 2] === "-prune" && words[i + 3] === "-o") {
      exclude.push(quote(`:(exclude)${(words[i + 1] ?? "").replace(/^\.\//, "").replace(/\/\*$/, "")}`))
      i += 3
    }
    else if ((word === "-not" || word === "!") && words[i + 1] === "-path") {
      exclude.push(quote(`:(exclude)${(words[i += 2] ?? "").replace(/^\.\//, "")}`))
    } else if (!["-o", "(", ")", "-print"].includes(word)) return null
  }
  if (!names.length) return null
  const folders = (starts.length ? starts : ["."]).map(start => start.replace(/^\.(?:\/|$)/, "").replace(/\/+$/, ""))
  const specs = folders.flatMap(folder => names.map(({glob, value}) => quote(`:(${glob})${folder ? `${folder}/` : ""}**/${value}`)))
  return `${inCheckout} -- ${[...specs, ...exclude].join(" ")}`
}

/** What to send in place of one refused lookup. null: nothing means the same. */
const instead = (context: Context, lookup: Command, agent: string): string | null => {
  const raw = (word: Word): string => context.text.slice(word.from, word.to)
  const {name} = lookup
  const words = texts(lookup.words)
  const files = lookup.words.filter(word => !word.text.startsWith("-"))
  if (["less", "more", "bat", "batcat", "tac"].includes(name)) return files.length ? `${agent} read ${files.map(raw).join(" ")}` : null
  if (name === "tail") {
    const kept = lookup.words.filter(word => !(/^(?:[-+](?!-).*[fF]|--)/.test(word.text) && startsMore(name, [word.text])))
    return files.length && !startsMore(name, texts(kept)) ? `${agent} read --as=tail ${kept.map(raw).join(" ")}` : null
  }
  if (name === "tree") {
    const folder = files.at(-1)
    return folder && inside(context, lookup.dir ?? "", folder.text) && existsSync(path.resolve(context.base, lookup.dir ?? "", folder.text))
      ? `${inCheckout} -- ${raw(folder)}` : inCheckout
  }
  if (name === "find") {
    if (words.some(word => /^-(?:exec|ok|delete|fprint|fls|files0-from(?:=|$)|follow$|L$)/.test(word))) return null
    let i = 0
    while (/^-[HLP]$/.test(words[i] ?? "")) i += 1
    const starts: string[] = []
    while (i < words.length && !/^(?:-|\(|!)/.test(words[i]!)) starts.push(words[i++]!)
    if (starts.some(start => !inside(context, lookup.dir ?? "", start))) return null
    return listNames(context, lookup) ?? `${agent} find --as=find ${lookup.words.map(raw).join(" ")}`
  }
  if (name === "rg" || name === "ripgrep" || name === "ag" || name === "ack") {
    const kept = lookup.words.filter(word => !/^(?:--no-ignore\S*|--unrestricted|-u+)$/.test(word.text))
    if ((name === "ag" || name === "ack") && kept.some(word => word.text.startsWith("-") && !/^-[inwl]+$/.test(word.text))) return null
    if (startsMore("rg", texts(kept)) || kept.every(word => word.text.startsWith("-")) || kept.some(word => /^--(?:pre|hostname-bin|open-files)|^-[a-zA-Z]*[uO]/.test(word.text))) return null
    return `${agent} find --as=rg ${kept.map(raw).join(" ")}`
  }
  if (name === "grep" || name === "egrep" || name === "fgrep") return gitGrep(context, lookup, agent)
  return null
}

const REFUSABLE = new Set([...SEARCHES, ...READERS, "less", "more", "bat", "batcat", "tac", "tree", "ag", "ack", "ripgrep"])

/** Whether a refusal of this program is a refusal of a lookup. */
export const isLookup = (name: string): boolean => REFUSABLE.has(name)

/** The complete command to send where the guard refused a lookup, with every lookup in it answered. */
export function suggestLookups(command: string, where: Where): string | undefined {
  const scan = scanOf(command)
  if (scan.opaque) return
  const context = contextOf(command, where)
  const replaced = new Map<number, Edit>()
  for (const lookup of scan.commands) {
    if (!REFUSABLE.has(lookup.name)) continue
    const words = texts(lookup.words)
    // Writing has its own permission; only what would make the guard refuse the lookup counts here.
    if (isBounded(lookup.name, {words, fed: lookup.fed, writes: output(lookup).length > 0}, true)) continue
    if (lookup.xargs || lookup.sudo || lookup.dir === null) return
    const agent = agentFor(context, where, lookup.dir)
    const text = instead(context, lookup, agent)
    if (text === null) continue
    replaced.set(lookup.at, {from: lookup.at, to: lastEnd(lookup), text})
  }
  if (!replaced.size) return
  const {command: whole} = rewriteWith(command, where, replaced, scan, context)
  return checkInspection("shell", {command: whole}, true, []).blocked ? undefined : whole
}

const known = new Map<string, {at: number; ok: boolean}>()

/** Whether this checkout's bin/agent starts and takes --as. Nothing is rewritten where it does not. */
export function agentRuns(agent: string, now = Date.now()): boolean {
  const last = known.get(agent)
  if (last && now - last.at < 60_000) return last.ok
  let ok = false
  try {
    ok = execFileSync(agent, ["--help"], {encoding: "utf8", timeout: 2000, stdio: ["ignore", "pipe", "ignore"]}).includes("--as=")
  } catch { /* Missing, or it fails to start: commands run as written. */ }
  if (known.size > 50) known.clear()
  known.set(agent, {at: now, ok})
  return ok
}
