const SEARCH = new Set(["rg", "grep", "egrep", "fgrep", "ag", "ack", "git grep","zgrep","ripgrep"])
const TREE = new Set(["find", "fd", "tree"])
export const DENIED_SHELL_COMMANDS = new Set([
  ...SEARCH, ...TREE, "cat", "sed", "head", "tail", "less", "more", "bat", "nl", "tac", "batcat", "zcat", "gsed",
])

export type Word = {text: string; from: number; to: number}
export type Redirect = {op: "<" | ">"; fd: string; target: string; from: number; to: number}
/** One command in command position at the top level: not inside a substitution or a script. */
export type Command = {
  /** The program's name; "git grep" for that pair. */
  name: string
  /** The program as written, and where it stands. For "git grep" this is "git". */
  program: string
  at: number
  after: number
  /** Options of git before "grep". */
  globals: string
  /** Where this stage of a pipeline starts and ends, and the separator after it. */
  stage: number
  end: number
  sep: string
  words: Word[]
  redirects: Redirect[]
  fed: boolean
  xargs: boolean
  sudo: boolean
  dir: string | null
}
/**
 * grouped: output of a loop, subshell or the like goes on into a pipe or file.
 * opaque: words in command position may not be commands.
 */
export type Scan = {commands: Command[]; grouped: boolean; opaque: boolean}

type Segment = {
  words: string[]
  spans: Word[]
  redirects: Redirect[]
  end: number
  // Input comes from a pipe, a redirect or xargs, so no file operand is needed.
  fed: boolean
  writes: boolean
  // Files named after ">". null: not a plain name.
  targets: (string | null)[]
}

// Printing or deleting lines, and plain substitutions. Every other sed script is refused: "w" writes a
// file and "e" runs a command, also as flags of "s", so an unescaped delimiter must end each part.
const ADDRESS = String.raw`(?:\d+|\$|\/(?:[^\/\\\n]|\\.)+\/)`
// One command of a script and the ";" after it. A ";" inside "s" belongs to the substitution.
const SED_PART = new RegExp(String.raw`\s*(?:(?:${ADDRESS}(?:,(?:${ADDRESS}|\+\d+))?)?[pdq]|s([/|#,])(?:(?!\1)[^\n\\]|\\.)*\1(?:(?!\1)[^\n\\]|\\.)*\1g?)\s*(?:;|$)`, "y")
const sedPrints = (script: string): boolean => {
  SED_PART.lastIndex = 0
  do if (!SED_PART.test(script)) return false
  while (SED_PART.lastIndex < script.length)
  return true
}
const CHECK = /(?:^|\s)cargo (?:test|build|check|clippy|nextest|fmt)(?:[\s)]|$)/

// Folders that may hold what Git ignores, or lie outside the checkout.
const WIDE = /^(?:(?:\.{1,2}\/*)+|\/*|~.*|\*)$/

const isRecursive = (words: string[]): boolean =>
  words.some(word => /^-[a-zA-Z]*[rR]|^--(?:recursive|dereference-recursive|directories)/.test(word))

/** What grep searches: its words without options, their values and the pattern. */
export const grepOperands = (words: string[]): string[] => {
  const rest: string[] = []
  let given = false
  for (let i = 0; i < words.length; i += 1) {
    const word = words[i]
    if (word === "--") {
      rest.push(...words.slice(i + 1))
      break
    }
    if (/^--(?:regexp|file)(?:=|$)|^-[^-ABCmdDef]*[ef]/.test(word)) given = true
    if (/^-[^-ABCmdDef]*[ABCmdDef]$|^--(?:regexp|file|(?:after-|before-)?context|max-count|include|exclude|exclude-dir|exclude-from|directories|devices|label)$/.test(word)) i += 1
    else if (!word.startsWith("-") || word === "-") rest.push(word)
  }
  return given ? rest : rest.slice(1)
}

// A refusal costs the agent a whole step. Let a read-only command run when the host's output
// cap is enough to bound it. Refuse the rest: writes, commands that start others, commands that
// follow or wait, and walks through folders that Git ignores.
// Long options that start a program or never end. Git and tail take them shortened.
const BARRED: Record<string, readonly string[]> = {
  rg: ["pre", "hostname-bin"], ripgrep: ["pre", "hostname-bin"],
  "git grep": ["open-files-in-pager", "ext-grep", "textconv", "no-index"], tail: ["follow", "retry"],
}

/** Whether a search or a read has an option that makes it more than that, wherever the option stands. */
export const startsMore = (command: string, words: readonly string[]): boolean => words.some(word => {
  // The old forms of tail, such as -10f, -cf and +f, follow too.
  if (command === "tail" && /^[-+](?!-).*[fF]/.test(word)) return true
  if (command === "git grep" && /^-[a-zA-Z0-9]*O/.test(word)) return true
  const name = /^--([^=]+)/.exec(word)?.[1]
  return !!name && !(command === "git grep" && name === "text") && !!BARRED[command]?.some(long => long.startsWith(name))
})

const ESCAPES = /^(?:\/|~)|(?:^|\/)\.\.(?:\/|$)/

const SAFE_GIT_CONFIG = /^(?:color\.|core\.quotepath=)/i

const SAFE_SED_LONG = new Set([
  "quiet", "silent", "regexp-extended", "in-place", "separate",
  "unbuffered", "null-data", "binary", "posix", "sandbox", "follow-symlinks",
])

const parseSedArgs = (words: string[]): { hasExpr: boolean; scripts: string[]; operands: string[]; invalid: boolean } => {
  let hasExpr = false
  let invalid = false
  const scripts: string[] = []
  const operands: string[] = []
  let afterDashDash = false
  for (let i = 0; i < words.length; i += 1) {
    const w = words[i]!
    if (afterDashDash) {
      operands.push(w)
      continue
    }
    if (w === "--") {
      afterDashDash = true
      continue
    }
    if (w.startsWith("--")) {
      const eq = w.indexOf("=")
      const name = eq < 0 ? w.slice(2) : w.slice(2, eq)
      if (name.length >= 2 && "expression".startsWith(name)) {
        hasExpr = true
        if (eq >= 0) scripts.push(w.slice(eq + 1))
        else if (i + 1 < words.length) scripts.push(words[++i]!)
        else invalid = true
        continue
      }
      if (name.length >= 2 && "line-length".startsWith(name)) {
        if (eq < 0) {
          if (i + 1 < words.length) i += 1
          else invalid = true
        }
        continue
      }
      if (name.length >= 2 && "in-place".startsWith(name)) continue
      if (eq < 0 && SAFE_SED_LONG.has(name)) continue
      invalid = true
      continue
    }
    if (w.startsWith("-") && w.length > 1) {
      const body = w.slice(1)
      let ok = true
      for (let j = 0; j < body.length; j += 1) {
        const ch = body[j]!
        if (ch === "e") {
          hasExpr = true
          const rest = body.slice(j + 1)
          if (rest.length > 0) scripts.push(rest)
          else if (i + 1 < words.length) scripts.push(words[++i]!)
          else invalid = true
          break
        }
        if (ch === "l") {
          const rest = body.slice(j + 1)
          if (rest.length === 0) {
            if (i + 1 < words.length) i += 1
            else invalid = true
          }
          break
        }
        if (ch === "i") break // remaining chars in word are optional backup suffix
        if (!"nErsuzb".includes(ch)) {
          ok = false
          break
        }
      }
      if (!ok) invalid = true
      continue
    }
    operands.push(w)
  }
  return { hasExpr, scripts, operands, invalid }
}

export const isBounded = (command: string, {words, fed, writes}: Pick<Segment, "words" | "fed" | "writes">, mayEdit: boolean): boolean => {
  if (writes && !mayEdit) return false
  const flags = words.filter(word => word.startsWith("-") && word.length > 1)
  const plain = words.filter(word => !word.startsWith("-"))
  const has = (pattern: RegExp) => flags.some(flag => pattern.test(flag))
  if (command === "find" || command === "fd") {
    if (has(/^-(?:exec|ok|delete|fprint|fls)|^--exec/)) return false
    if (command === "fd") {
      if (has(/^--(?:no-ignore|unrestricted|follow)|^-[a-zA-Z0-9]*[uILxX]/)) return false
      const paths = plain.slice(1)
      if (paths.some(p => ESCAPES.test(p))) return false
      for (let i = 0; i < words.length; i++) {
        const w = words[i]!
        const sp =
          w === "--search-path" || w === "--base-directory"
            ? words[i + 1]
            : w.startsWith("--search-path=")
              ? w.slice("--search-path=".length)
              : w.startsWith("--base-directory=")
                ? w.slice("--base-directory=".length)
                : undefined
        if (sp !== undefined && ESCAPES.test(sp)) return false
      }
      return true
    }
    if (has(/^(?:-L$|-follow$|-files0-from(?:=|$))/)) return false
    let idx = 0
    while (/^-[HLP]$/.test(words[idx] ?? "")) idx += 1
    const starts: string[] = []
    while (idx < words.length && !/^(?:-|\(|!)/.test(words[idx]!)) starts.push(words[idx++]!)
    if (starts.some(s => ESCAPES.test(s))) return false
    if (starts.length > 0 && starts.every(s => !WIDE.test(s) && !/^\.\/(?:\.\/)*\.?$/.test(s))) return true
    const depthIdx = words.indexOf("-maxdepth")
    const depthRaw = depthIdx >= 0 ? words[depthIdx + 1] : undefined
    return depthRaw !== undefined && /^\d+$/.test(depthRaw) && Number(depthRaw) <= 2
  }
  if (startsMore(command, words)) return false
  // Lists the files that Git does not ignore.
  if (command === "rg" && words.includes("--files") && !has(/^--(?:pre|hostname-bin|no-ignore|unrestricted)|^-[a-zA-Z]*u/)) return true
  if (!fed && plain.length === 0) return false
  if (command === "cat" || command === "nl" || command === "head") return true
  if (command === "tail") return !has(/^-[a-zA-Z0-9]*[fF]|^--(?:follow|retry)/)
  if (command === "sed") {
    if (mayEdit && inPlace(words)) {
      if (has(/^-[^-]*f|^--file/)) return false
      const parsed = parseSedArgs(words)
      if (parsed.invalid) return false
      const scripts = parsed.hasExpr ? parsed.scripts : parsed.operands.slice(0, 1)
      const named = parsed.hasExpr ? parsed.operands : parsed.operands.slice(1)
      return named.length > 0 && scripts.length > 0 && scripts.every(sedPrints)
    }
    if (has(/^(?!-(?:[nErsu]+|e)$|--(?:quiet|silent|regexp-extended)$)/)) return false
    const scripts = words.includes("-e") ? words.filter((_, i) => words[i - 1] === "-e") : plain.slice(0, 1)
    return (fed || plain.length > scripts.length) && scripts.length > 0 && scripts.every(sedPrints)
  }
  // A folder the agent names, such as a log folder that Git ignores, is searched as asked.
  const last = words.at(-1) ?? ""
  if (command === "rg" && plain.length > 1 && last === plain.at(-1) && last.includes("/") && !/^(?:!|\*)/.test(last) && !WIDE.test(last) &&
      !words.at(-2)!.startsWith("-") && !has(/^--(?:pre|hostname-bin|open-files)/)) return true
  if (["rg", "ripgrep", "git grep"].includes(command))
    return !has(/^--(?:pre|hostname-bin|no-ignore|open-files|unrestricted)|^-[a-zA-Z]*[uO]/)
  if (["grep", "egrep", "fgrep"].includes(command)) {
    const operands = grepOperands(words)
    if (fed && operands.length === 0 && !isRecursive(words)) return true
    return operands.length > 0 && !(isRecursive(words) && operands.some(word => WIDE.test(word)))
  }
  return false
}

export const plainName = (word: string): string | null => {
  const name = /^'([^']+)'$|^"([^"]+)"$|^([^'"]+)$/.exec(word)
  const text = name?.[1] ?? name?.[2] ?? name?.[3]
  return text && !/[$`*?[\]{}~\\\n]/.test(text) ? text : null
}

const readAnsiCQuote = (src: string, start: number): { text: string; end: number } => {
  let i = start
  let text = ""
  const len = src.length
  while (i < len && src[i] !== "'") {
    if (src[i] === "\\" && i + 1 < len) {
      const next = src[i + 1]!
      if (next === "x") {
        const hex = /^[0-9a-fA-F]{1,2}/.exec(src.slice(i + 2))?.[0]
        if (hex) {
          text += String.fromCharCode(parseInt(hex, 16))
          i += 2 + hex.length
          continue
        }
      }
      if (next === "u" || next === "U") {
        const pattern = next === "u" ? /^[0-9a-fA-F]{1,4}/ : /^[0-9a-fA-F]{1,8}/
        const hex = pattern.exec(src.slice(i + 2))?.[0]
        if (hex) {
          const cp = parseInt(hex, 16)
          if (cp <= 0x10ffff) {
            text += String.fromCodePoint(cp)
            i += 2 + hex.length
            continue
          }
        }
      }
      if (next >= "0" && next <= "7") {
        const oct = /^[0-7]{1,3}/.exec(src.slice(i + 1))?.[0]!
        text += String.fromCharCode(parseInt(oct, 8) & 0xff)
        i += 1 + oct.length
        continue
      }
      text += next === "n" ? "\n" : next === "r" ? "\r" : next === "t" ? "\t" : next
      i += 2
      continue
    }
    text += src[i]
    i += 1
  }
  return { text, end: i < len ? i + 1 : i }
}

const readHeredocDelimAt = (src: string, start: number): { end: string; tabs: boolean; quoted: boolean; next: number } => {
  const len = src.length
  let i = start
  const tabs = src[i] === "-"
  if (tabs) i += 1
  while (i < len && isWhitespace(src[i])) i += 1
  let end = ""
  let quoted = false
  while (i < len) {
    const c = src[i]!
    if (isWhitespace(c) || c === "\n" || c === ";" || c === "|" || c === "&" || c === "(" || c === ")" || c === ">" || c === "<") {
      break
    }
    if (c === "\\") {
      if (src[i + 1] === "\n") {
        i += 2
        continue
      }
      if (src[i + 1] === "\r" && src[i + 2] === "\n") {
        i += 3
        continue
      }
      quoted = true
      if (i + 1 < len) {
        end += src[i + 1]
        i += 2
      } else {
        i += 1
      }
      continue
    }
    if (c === "$" && src[i + 1] === "'") {
      quoted = true
      const parsed = readAnsiCQuote(src, i + 2)
      end += parsed.text
      i = parsed.end
      continue
    }
    if (c === "'") {
      quoted = true
      i += 1
      while (i < len && src[i] !== "'") {
        end += src[i]
        i += 1
      }
      if (i < len && src[i] === "'") i += 1
      continue
    }
    if (c === '"') {
      quoted = true
      i += 1
      while (i < len && src[i] !== '"') {
        if (src[i] === "\\") {
          if (src[i + 1] === "\n") {
            i += 2
            continue
          }
          if (src[i + 1] === "\r" && src[i + 2] === "\n") {
            i += 3
            continue
          }
          if (i + 1 < len && "\"\\$`".includes(src[i + 1]!)) {
            end += src[i + 1]
            i += 2
            continue
          }
        }
        end += src[i]
        i += 1
      }
      if (i < len && src[i] === '"') i += 1
      continue
    }
    end += c
    i += 1
  }
  return { end, tabs, quoted, next: i }
}

const applySetPipefail = (words: string[], current: boolean): boolean => {
  let next = current
  for (let idx = 0; idx < words.length; idx += 1) {
    const w = words[idx]!
    if (w === "--") break
    if (/^-[a-zA-Z]*o$/.test(w)) {
      if (words[idx + 1] === "pipefail") next = true
      idx += 1
    } else if (/^\+[a-zA-Z]*o$/.test(w)) {
      if (words[idx + 1] === "pipefail") next = false
      idx += 1
    } else if (w === "-opipefail") {
      next = true
    } else if (w === "+opipefail") {
      next = false
    }
  }
  return next
}

const ASSIGN_Y = /([A-Za-z_]\w*)=([\w./@+-]+)[ \t]*(?=[\n;]|&&)/y
const SEP_Y = /(?:\|\||&&|\|&|[|;&\n)])?/y
const REDIRECT_Y = /(?:\d*|&)([<>])([<>&|]*)\s*((?:'[^'\n]*'|"[^"\n]*"|[^\s;|)'"])*)/y
const REDIR_FD_RE = /^(?:\d*|&)/
const SAFE_REDIR_Y = />[>|]?\s*(?:\/dev\/null|&\d)/y
const PASSED_ON_Y = /[ \t]*(?:\|(?!\|)|(?:&|1)?>(?!&\d)(?![ \t]*\/dev\/null))/y

const collectTopLevelAssignments = (command: string): { name: string; value: string }[] => {
  const found: { name: string; value: string }[] = []
  const len = command.length
  let i = 0
  let parenDepth = 0
  let atStart = true
  let atWordStart = true
  let heredocs: Heredoc[] = []

  while (i < len) {
    if (isWhitespace(command[i])) {
      while (i < len && isWhitespace(command[i])) i += 1
      atWordStart = true
      continue
    }
    const ch = command[i]!

    if (ch === "#" && atWordStart) {
      while (i < len && command[i] !== "\n") i += 1
      continue
    }

    if (ch === "\n") {
      if (heredocs.length > 0) {
        const { next } = heredocBodies(command, i + 1, heredocs, "")
        heredocs = []
        i = next
      } else {
        i += 1
      }
      atStart = parenDepth === 0
      atWordStart = true
      continue
    }

    if (atStart && parenDepth === 0) {
      ASSIGN_Y.lastIndex = i
      const assign = ASSIGN_Y.exec(command)
      if (assign) {
        found.push({ name: assign[1]!, value: assign[2]! })
        i += assign[0].length
        atStart = false
        atWordStart = false
        continue
      }
    }

    if (ch === ";") {
      i += 1
      atStart = parenDepth === 0
      atWordStart = true
      continue
    }
    if (ch === "&" && command[i + 1] === "&") {
      i += 2
      atStart = parenDepth === 0
      atWordStart = true
      continue
    }
    if (ch === "|" && command[i + 1] === "|") {
      i += 2
      atStart = false
      atWordStart = true
      continue
    }
    if (ch === "|" || ch === "&") {
      i += 1
      atStart = false
      atWordStart = true
      continue
    }
    if (ch === "(") {
      parenDepth += 1
      i += 1
      atStart = false
      atWordStart = true
      continue
    }
    if (ch === ")") {
      parenDepth = Math.max(0, parenDepth - 1)
      i += 1
      atStart = false
      atWordStart = true
      continue
    }
    if (ch === "<" && command[i + 1] === "<" && command[i + 2] !== "<") {
      const delim = readHeredocDelimAt(command, i + 2)
      if (delim.end.length > 0 || delim.quoted) {
        heredocs.push({ end: delim.end, tabs: delim.tabs, quoted: delim.quoted })
      }
      i = delim.next
      atStart = false
      atWordStart = false
      continue
    }
    if (ch === "$" && command[i + 1] === "'") {
      i = readAnsiCQuote(command, i + 2).end
      atStart = false
      atWordStart = false
      continue
    }
    if (ch === "'") {
      i += 1
      while (i < len && command[i] !== "'") i += 1
      if (i < len) i += 1
      atStart = false
      atWordStart = false
      continue
    }
    if (ch === '"') {
      i += 1
      while (i < len && command[i] !== '"') {
        if (command[i] === "\\") {
          i += command[i + 1] === "\r" && command[i + 2] === "\n" ? 3 : 2
          continue
        }
        if (command[i] === "$" && command[i + 1] === "(") {
          i = extractParenSub(command, i + 2).end
          continue
        }
        if (command[i] === "`") {
          i = extractBacktickSub(command, i + 1).end
          continue
        }
        i += 1
      }
      if (i < len) i += 1
      atStart = false
      atWordStart = false
      continue
    }
    if (ch === "$" && command[i + 1] === "(") {
      i = extractParenSub(command, i + 2).end
      atStart = false
      atWordStart = false
      continue
    }
    if (ch === "`") {
      i = extractBacktickSub(command, i + 1).end
      atStart = false
      atWordStart = false
      continue
    }
    if (ch === "\\") {
      i += command[i + 1] === "\r" && command[i + 2] === "\n" ? 3 : 2
      atStart = false
      atWordStart = false
      continue
    }
    i += 1
    atStart = false
    atWordStart = false
  }
  return found
}

// Fills in names the command itself sets once to a plain path, as in "F=src/a.py; sed -i s/a/b/ $F".
// A name mentioned in any other way could hold something else by then, so it stays unknown.
export const fillNames = (command: string): string => {
  // PERF: COMP1 — skip assignment lexer pass when command contains no '='.
  if (!command.includes("=")) return command
  let text = command
  const seen = new Set<string>()
  for (const { name, value } of collectTopLevelAssignments(command)) {
    if (seen.has(name)) continue
    seen.add(name)
    const mentions = command.match(new RegExp(`(?<![\\w$])(?<!\\$\\{)${name}(?!\\w)|\\$\\{[!#]?${name}(?!\\})`, "g"))
    if (mentions?.length !== 1) continue
    const expand = new RegExp(`'[^']*'|(?<!\\\\)\\$(?:${name}(?!\\w)|\\{${name}\\})`, "g")
    text = text.replace(expand, (match) => match.startsWith("'") ? match : value)
  }
  return text
}

const inPlace = (words: string[]): boolean => words.some(word => /^(?:-[nErsuzb]*i|--in-place)/.test(word))

// What follows a closing word passes its output on.
const PASSED_ON = /^[ \t]*(?:\|(?!\|)|(?:&|1)?>(?!&\d)(?![ \t]*\/dev\/null))/

// Lines that hand their heredoc to a shell. Everywhere else a heredoc is text.
const RUNS_SHELL = /(?:^|[\s/|;&(])(?:(?:ba|da|k|z)?sh|ssh|eval|source)(?=[\s;|&<]|$)/

// Skips the bodies of the heredocs opened on this line. Returns where the next command starts,
// and the text a shell would still run: the whole body, or substitutions in an unquoted one.
type Heredoc = {end: string; tabs: boolean; quoted: boolean}
const heredocBodies = (src: string, from: number, open: Heredoc[], line: string): {next: number; run: string[]} => {
  const run: string[] = []
  let at = from
  for (const {end, tabs, quoted} of open) {
    const start = at
    let stop = src.length
    while (at < src.length) {
      const eol = src.indexOf("\n", at) < 0 ? src.length : src.indexOf("\n", at)
      const text = src.slice(at, eol)
      const closing = (tabs ? text.replace(/^\t+/, "") : text) === end
      if (closing) stop = at
      at = Math.min(eol + 1, src.length)
      if (closing) break
    }
    const body = src.slice(start, stop)
    if (RUNS_SHELL.test(line)) run.push(body)
    else if (!quoted) for (let i = 0; i < body.length; i += 1) {
      if (body[i] === "\\") { i += 1; continue }
      const sub = body.startsWith("$(", i) ? extractParenSub(body, i + 2) : body[i] === "`" ? extractBacktickSub(body, i + 1) : null
      if (sub) { run.push(sub.inner); i = sub.end - 1 }
    }
  }
  return {next: at, run}
}

const COMMAND_PREFIXES = new Set([
  "env",
  "command",
  "builtin",
  "exec",
  "nohup",
  "time",
  "nice",
  "stdbuf",
  "setsid",
  "ionice",
  "chrt",
  "sudo",
  "timeout",
  "xargs",
  "git",
  "!",
])

// Wrapper flags that consume the following shell word as their argument.
const WRAPPER_VALUE_FLAGS: Record<string, ReadonlySet<string>> = {
  git: new Set(["-C", "-c", "--git-dir", "--work-tree", "--namespace", "--config-env"]),
  nice: new Set(["-n", "--adjustment"]),
  stdbuf: new Set(["-i", "-o", "-e", "--input", "--output", "--error"]),
  ionice: new Set(["-c", "-n", "-p", "-P", "-u", "--class", "--classdata", "--pid", "--pgid", "--uid"]),
  chrt: new Set(["-p", "--pid", "-T", "-P", "-D", "--sched-runtime", "--sched-period", "--sched-deadline"]),
  env: new Set(["-u", "--unset", "-C", "--chdir", "-S", "--split-string", "-a"]),
  sudo: new Set(["-u", "-g", "-C", "-h", "-p", "-r", "-t", "-T", "-U"]),
  timeout: new Set(["-k", "--kill-after", "-s", "--signal"]),
  xargs: new Set([
    "-n",
    "-L",
    "-I",
    "-P",
    "-d",
    "-E",
    "-s",
    "-a",
    "--max-args",
    "--max-lines",
    "--replace",
    "--max-procs",
    "--delimiter",
    "--eof",
    "--max-chars",
    "--arg-file",
  ]),
  exec: new Set(["-a"]),
}

const SHELL_KEYWORDS = new Set([
  "if",
  "then",
  "elif",
  "else",
  "fi",
  "do",
  "done",
  "while",
  "until",
  "for",
  "case",
  "{",
  "}",
])

export type ShellGuardResult =
  // files: what cat, sed and the other inspection commands write, for an edit permission check.
  | { blocked: false; files?: string[] }
  | { blocked: true; command: string; reason: string }

const isWhitespace = (ch: string): boolean => ch === " " || ch === "\t" || ch === "\r"

const isDigit = (ch: string): boolean => ch >= "0" && ch <= "9"

const isEnvAssignment = (token: string): boolean =>
  /^[A-Za-z_][A-Za-z0-9_]*=/.test(token)

const baseCommandName = (token: string): string => {
  const slash = token.lastIndexOf("/")
  return slash >= 0 ? token.slice(slash + 1) : token
}

/** One command between two separators at the top level, outside brackets and quotes. */
export type Stage = {from: number; to: number; fed: boolean; dir: string | null}

/**
 * A recursive grep from "." or above, for walks.ts to bound: where its options may start, the folders
 * it searches (null: unknown), and whether "--include" limits which files it reads.
 */
export type Walk = {at: number; dirs: (string | null)[]; typed: boolean}

// Token-aware shell command checker that catches unbounded inspection
// only in command positions (start of command, after |, ||, ;, &, &&, newline, (, $(, `),
// avoiding false positives on quoted strings, commit messages, or arguments.
export const checkShellCommand = (command: string, mayEdit = false, stages?: Stage[], walks?: Walk[], found?: Scan): ShellGuardResult => {
  if (!command || typeof command !== "string") return { blocked: false }

  const files: (string | null)[] = []
  // Where "cd" has led so far, relative to the start. null: unknown.
  let folder: string | null = ""
  // How many subshells and substitutions deep.
  let level = 0
  // How many substitutions and scripts deep. 1: the command's own text, where positions hold.
  let nest = 0
  // A pipe reports its last command's status, so it hides whether a check passed.
  let hidden = false
  const place = (name: string | null): string | null =>
    name?.startsWith("/") ? name : name === null || folder === null ? null : folder === "" ? name : `${folder}/${name}`
  const note = (command: string, ahead: Segment): void => {
    files.push(...ahead.targets.map(place))
    if (command !== "sed" || !inPlace(ahead.words)) return
    const parsed = parseSedArgs(ahead.words)
    const named = parsed.hasExpr ? parsed.operands : parsed.operands.slice(1)
    files.push(...named.length ? named.map(plainName).map(place) : [null])
  }

  // Leaves a recursive grep to the caller if nothing else is wrong with it.
  const leave = (command: string, {words, fed, writes}: Segment, at: number): boolean => {
    if (!walks || level !== 1 || fed || writes || !["grep", "egrep", "fgrep"].includes(command) || !isRecursive(words)) return false
    if (words.every(word => word.startsWith("-")) && !words.some(word => /^(?:--regexp=|-[^-ABCmdDef]*e.)/.test(word))) return false
    const wide = grepOperands(words).filter(word => WIDE.test(word))
    if (wide.some(word => /^[~/]/.test(word))) return false
    const dirs = wide.length ? wide.map(word => word === "*" ? "." : word) : ["."]
    walks.push({at, dirs: dirs.map(place), typed: words.some(word => word.startsWith("--include"))})
    return true
  }

  const scan = (src: string): string | null => {
    const outer = level
    level += 1
    nest += 1
    const hit = scanText(src)
    nest -= 1
    level = outer
    return hit
  }

  const scanText = (src: string): string | null => {
    type BlockFrame =
      | { kind: "case"; phase: "word" | "subject" | "pattern" | "body"; pipefail: boolean; conditionalPipefail: boolean }
      | { kind: "paren"; funcDef: boolean; pipefail: boolean; conditionalPipefail: boolean }
      | { kind: "if" | "loop" | "brace"; pipefail: boolean; conditionalPipefail: boolean }

    const floor = level
    let i = 0
    const len = src.length
    let atCommandPos = true
    let activeWrapper: string | null = null
    let wrapperPositionalToSkip = 0
    let skipNextWord = false
    let scanNextWord = false
    let piped = false
    // Under sudo, or with output redirected before the command name.
    let refused = false
    let gitRefused = false
    let pendingGitFlag: "-c" | "-C" | "--git-dir" | "--work-tree" | "--config-env" | null = null
    let pipefail = false
    let conditionalPipefail = false
    const blockStack: BlockFrame[] = []
    let start = 0
    let source = ""
    let redirected = false
    let wrapperAt = 0
    let wrapperEnd = 0
    let wrappers = new Set<string>()
    let line = 0
    let heredocs: Heredoc[] = []
    let prevSep = ""
    let conditionalCd = false
    let cdInChain = false

    const readWord = (scanSubs = true): { token: string; quoted: boolean; quotedBeforeEq: boolean; seenEq: boolean; hit: string | null } => {
      let token = ""
      let quoted = false
      let seenEq = false
      let quotedBeforeEq = false

      while (i < len) {
        const c = src[i]
        if (
          isWhitespace(c) ||
          c === "\n" ||
          c === ";" ||
          c === "|" ||
          c === "&" ||
          c === "(" ||
          c === ")" ||
          c === ">" ||
          c === "<"
        ) {
          break
        }

        if (c === "\\") {
          if (src[i + 1] === "\n") {
            i += 2
            continue
          }
          if (src[i + 1] === "\r" && src[i + 2] === "\n") {
            i += 3
            continue
          }
          if (!seenEq) quotedBeforeEq = true
          if (i + 1 < len) {
            token += src[i + 1]
            i += 2
          } else {
            i += 1
          }
          continue
        }

        if (c === "$" && src[i + 1] === "'") {
          quoted = true
          if (!seenEq) quotedBeforeEq = true
          const parsed = readAnsiCQuote(src, i + 2)
          token += parsed.text
          i = parsed.end
          continue
        }

        if (c === "'") {
          quoted = true
          if (!seenEq) quotedBeforeEq = true
          i += 1
          while (i < len && src[i] !== "'") {
            token += src[i]
            i += 1
          }
          if (i < len && src[i] === "'") i += 1
          continue
        }

        if (c === '"') {
          quoted = true
          if (!seenEq) quotedBeforeEq = true
          i += 1
          while (i < len && src[i] !== '"') {
            if (src[i] === "\\") {
              if (src[i + 1] === "\n") {
                i += 2
                continue
              }
              if (src[i + 1] === "\r" && src[i + 2] === "\n") {
                i += 3
                continue
              }
              if (i + 1 < len) {
                token += src[i + 1]
                i += 2
                continue
              }
            }
            if (src[i] === "$" && src[i + 1] === "(") {
              const sub = extractParenSub(src, i + 2)
              if (scanSubs) {
                const hit = scan(sub.inner)
                if (hit) return { token, quoted, quotedBeforeEq, seenEq, hit }
              }
              i = sub.end
              continue
            }
            if (src[i] === "`") {
              const sub = extractBacktickSub(src, i + 1)
              if (scanSubs) {
                const hit = scan(sub.inner)
                if (hit) return { token, quoted, quotedBeforeEq, seenEq, hit }
              }
              i = sub.end
              continue
            }
            token += src[i]
            i += 1
          }
          if (i < len && src[i] === '"') i += 1
          continue
        }

        if (c === "$" && src[i + 1] === "(") {
          const sub = extractParenSub(src, i + 2)
          if (scanSubs) {
            const hit = scan(sub.inner)
            if (hit) return { token, quoted, quotedBeforeEq, seenEq, hit }
          }
          i = sub.end
          continue
        }

        if (c === "`") {
          const sub = extractBacktickSub(src, i + 1)
          if (scanSubs) {
            const hit = scan(sub.inner)
            if (hit) return { token, quoted, quotedBeforeEq, seenEq, hit }
          }
          i = sub.end
          continue
        }

        if (c === "=" && !seenEq) {
          seenEq = true
        }
        token += c
        i += 1
      }

      return { token, quoted, quotedBeforeEq, seenEq, hit: null }
    }

    const record = (name: string, program: string, at: number, after: number, globals: string): void => {
      if (nest !== 1) return
      const {spans, redirects, end, fed} = segment()
      SEP_Y.lastIndex = end
      const sep = SEP_Y.exec(src)![0]
      found!.commands.push({name, program, at, after, globals, stage: start, end, sep, words: spans, redirects, fed,
        xargs: wrappers.has("xargs"), sudo: refused, dir: folder})
    }

    // Reads ahead to the end of this command. The caller still scans the same text for substitutions.
    const segment = (): Segment => {
      const from = i
      const words: string[] = []
      let fed = piped || redirected
      let writes = false
      const targets: (string | null)[] = []
      const spans: Word[] = []
      const redirects: Redirect[] = []
      while (i < len) {
        const sc = src[i]!
        if ((sc === "\n" || sc === ";" || sc === "|" || sc === "&" || sc === ")") && !(sc === "&" && src[i + 1] === ">")) break
        if (isWhitespace(sc)) { i += 1; continue }
        if (sc === "#") break
        if (sc === "<" || sc === ">" || sc === "&" || isDigit(sc)) {
          REDIRECT_Y.lastIndex = i
          const redirect = REDIRECT_Y.exec(src)
          if (redirect) {
            redirects.push({op: redirect[1] as "<" | ">", fd: REDIR_FD_RE.exec(redirect[0])![0],
              target: redirect[2] === "&" ? `&${redirect[3]}` : redirect[3], from: i, to: i + redirect[0].length})
            if (redirect[1] === "<") fed = true
            else if (redirect[3] !== "/dev/null" && !(redirect[2] === "&" && /^\d+$/.test(redirect[3]))) {
              writes = true
              targets.push(plainName(redirect[3]))
            }
            i += redirect[0].length
            continue
          }
        }
        const at = i
        const {token, quoted} = readWord(false)
        if (token.length > 0 || quoted) {
          words.push(token)
          if (i !== at) spans.push({text: token, from: at, to: i})
        }
        if (i === at) i += 1
      }
      const end = i
      i = from
      return {words, spans, redirects, end, fed, writes, targets}
    }

    while (i < len) {
      const ch = src[i]

      // Skip horizontal whitespace
      if (isWhitespace(ch)) {
        i += 1
        continue
      }

      // Comment to end of line
      if (ch === "#") {
        while (i < len && src[i] !== "\n") i += 1
        continue
      }

      // Command separators reset command position
      if (ch === "\n" || ch === ";" || ch === "|" || ch === "&" || ch === "(") {
        const topBlock = blockStack.at(-1)
        if (topBlock?.kind === "case" && topBlock.phase === "pattern" && (ch === "(" || ch === "|")) {
          i += 1
          piped = false
          atCommandPos = false
          continue
        }
        if (ch === ";" && topBlock?.kind === "case" && topBlock.phase === "body" &&
            (src.startsWith(";;&", i) || src.startsWith(";;", i) || src.startsWith(";&", i))) {
          source = src.slice(start, i)
          if (level === 1) stages?.push({from: start, to: i, fed: piped, dir: folder})
          i += src.startsWith(";;&", i) ? 3 : 2
          topBlock.phase = "pattern"
          if (conditionalCd) folder = null
          conditionalCd = false
          cdInChain = false
          pipefail = topBlock.pipefail
          conditionalPipefail = topBlock.conditionalPipefail
          piped = false
          prevSep = ";;"
          start = i
          wrappers = new Set()
          redirected = refused = gitRefused = false
          pendingGitFlag = null
          atCommandPos = false
          activeWrapper = null
          wrapperPositionalToSkip = 0
          skipNextWord = false
          scanNextWord = false
          continue
        }
        source = src.slice(start, i)
        if (level === 1) stages?.push({from: start, to: i, fed: piped, dir: folder})
        if (ch === "\n") {
          const {next, run} = heredocBodies(src, i + 1, heredocs, src.slice(line, i))
          for (const text of run) {
            const hit = scan(text)
            if (hit) return hit
          }
          // Leave the newline before the next command for the code below.
          if (heredocs.length) i = next - 1
          heredocs = []
          line = i + 1
        }
        if (ch === "(" && found && nest === 1) {
          // "<(...)" feeds another command, "a=(...)" holds words, "name()" defines a function.
          if (src[i - 1] === "<" || src[i - 1] === ">") found.grouped = true
          else if (src[i - 1] === "=" || /^\(\s*\)/.test(src.slice(i)) && /[\w-]\s*$/.test(src.slice(0, i))) found.opaque = true
        }
        if (ch === "|" && src[i + 1] !== ch && CHECK.test(source) && !pipefail) hidden = true
        let sep: string
        if ((ch === "|" || ch === "&") && src[i + 1] === ch) {
          sep = ch + ch
          i += 2
          piped = false
        } else {
          sep = ch === "|" && src[i + 1] === "&" ? "|&" : ch
          piped = ch === "|" || (ch === "\n" || ch === "(") && piped && source.trim() === ""
          i += sep === "|&" ? 2 : 1
        }
        if (sep === "||" && cdInChain) {
          folder = null
          conditionalCd = false
          cdInChain = false
        } else if (sep === ";" || sep === "\n") {
          if (conditionalCd) folder = null
          conditionalCd = false
          cdInChain = false
        }
        if ((sep === "||" || sep === ";" || sep === "\n") && conditionalPipefail) {
          pipefail = false
          conditionalPipefail = false
        }
        prevSep = sep
        if (ch === "(") {
          blockStack.push({
            kind: "paren",
            funcDef: /^\(\s*\)/.test(src.slice(i - 1)) && src[i - 2] !== "=",
            pipefail,
            conditionalPipefail,
          })
          level += 1
        }
        start = i
        wrappers = new Set()
        redirected = refused = gitRefused = false
        pendingGitFlag = null
        atCommandPos = !(ch === "\n" && topBlock?.kind === "case" && topBlock.phase !== "body")
        activeWrapper = null
        wrapperPositionalToSkip = 0
        skipNextWord = false
        scanNextWord = false
        continue
      }

      if (ch === ")") {
        i += 1
        const topBlock = blockStack.at(-1)
        if (topBlock?.kind === "case" && topBlock.phase === "pattern") {
          topBlock.phase = "body"
          start = i
          wrappers = new Set()
          redirected = refused = gitRefused = false
          pendingGitFlag = null
          atCommandPos = true
          activeWrapper = null
          wrapperPositionalToSkip = 0
          skipNextWord = false
          scanNextWord = false
          continue
        }
        if (found && nest === 1) {
          PASSED_ON_Y.lastIndex = i
          if (PASSED_ON_Y.test(src)) found.grouped = true
        }
        let funcBodyFollows = false
        if (topBlock?.kind === "paren") {
          blockStack.pop()
          pipefail = topBlock.pipefail
          conditionalPipefail = topBlock.conditionalPipefail
          funcBodyFollows = topBlock.funcDef && /^\s*(?:\{|\(|if\b|while\b|until\b|for\b|case\b)/.test(src.slice(i))
        }
        level = Math.max(floor, level - 1)
        atCommandPos = funcBodyFollows
        activeWrapper = null
        wrapperPositionalToSkip = 0
        skipNextWord = false
        scanNextWord = false
        pendingGitFlag = null
        continue
      }

      // Handle redirections with optional leading fd digits: e.g. < file, > /dev/null, 2>/dev/null, 2>&1
      let redirPos = i
      while (redirPos < len && isDigit(src[redirPos])) redirPos += 1
      if (redirPos < len && (src[redirPos] === ">" || src[redirPos] === "<")) {
        const op = src[redirPos]
        if (op === "<") redirected = true
        // Written before the command name, as in "> file cat x".
        else if (atCommandPos) {
          SAFE_REDIR_Y.lastIndex = redirPos
          if (!SAFE_REDIR_Y.test(src)) refused = true
        }
        if (op === "<" && src[redirPos + 1] === "<" && src[redirPos + 2] !== "<") {
          const delim = readHeredocDelimAt(src, redirPos + 2)
          if (delim.end.length > 0 || delim.quoted) {
            heredocs.push({ end: delim.end, tabs: delim.tabs, quoted: delim.quoted })
          }
          i = delim.next
          continue
        }
        i = redirPos + 1
        if (i < len && (src[i] === op || src[i] === "&" || (op === ">" && src[i] === "|") || (op === "<" && src[i] === ">"))) {
          i += 1
          if (op === "<" && i < len && src[i] === "<") i += 1 // <<<
        }
        // If target is glued (no whitespace), consume it now; otherwise skip the next word.
        if (i < len && !isWhitespace(src[i]) && src[i] !== "\n" && src[i] !== ";" && src[i] !== "|" && src[i] !== "&") {
          const target = readWord()
          if (target.hit) return target.hit
        } else {
          skipNextWord = true
        }
        continue
      }

      const at = i
      const word = readWord()
      if (word.hit) return word.hit
      const { token, quoted, quotedBeforeEq, seenEq } = word
      const rawWord = src.slice(at, i)

      if (token.length === 0 && (!skipNextWord || /^(?:\\\r?\n)*$/.test(rawWord))) continue

      if (skipNextWord) {
        skipNextWord = false
        if (pendingGitFlag !== null) {
          const hasSub = /\$\(|`/.test(rawWord)
          if (pendingGitFlag === "-c" && (hasSub || !SAFE_GIT_CONFIG.test(token))) gitRefused = true
          else if (pendingGitFlag === "--config-env") gitRefused = true
          else if (
            (pendingGitFlag === "-C" || pendingGitFlag === "--git-dir" || pendingGitFlag === "--work-tree") &&
            (hasSub || token.includes("$") || rawWord.includes("$") || ESCAPES.test(token))
          ) {
            gitRefused = true
          }
          pendingGitFlag = null
        }
        if (scanNextWord) {
          scanNextWord = false
          const hit = scan(token)
          if (hit) return hit
        }
        continue
      }

      const topBlock = blockStack.at(-1)
      if (topBlock?.kind === "case") {
        if (topBlock.phase === "word") {
          topBlock.phase = "subject"
          continue
        }
        if (topBlock.phase === "subject") {
          if (!quoted && token === "in") topBlock.phase = "pattern"
          continue
        }
        if (topBlock.phase === "pattern") {
          if (!quoted && token === "esac" && !/^[ \t]*[)|]/.test(src.slice(i))) {
            blockStack.pop()
            pipefail = topBlock.pipefail
            conditionalPipefail = topBlock.conditionalPipefail
            atCommandPos = false
          }
          continue
        }
        if (topBlock.phase === "body" && atCommandPos && !quoted && token === "esac") {
          blockStack.pop()
          pipefail = topBlock.pipefail
          conditionalPipefail = topBlock.conditionalPipefail
          atCommandPos = false
          continue
        }
      }

      if (!atCommandPos) {
        continue
      }

      // Env assignment (e.g. FOO=1, FOO="1", FOO='1'): only valid if the NAME= prefix itself wasn't quoted.
      if (!quotedBeforeEq && seenEq && isEnvAssignment(token)) {
        continue
      }

      if (!quoted && token === "function") {
        skipNextWord = true
        activeWrapper = null
        wrapperPositionalToSkip = 0
        continue
      }
      if (!quoted && token === "coproc") {
        if (/^[ \t]+[A-Za-z_][A-Za-z0-9_]*[ \t]*(?:\{|\(|(?:case|if|while|until|for)(?=[\s;|&()]))/.test(src.slice(i))) {
          skipNextWord = true
        }
        activeWrapper = null
        wrapperPositionalToSkip = 0
        continue
      }

      if (!quoted && SHELL_KEYWORDS.has(token)) {
        if (token === "case") {
          blockStack.push({ kind: "case", phase: "word", pipefail, conditionalPipefail })
          atCommandPos = false
        } else if (token === "if") {
          blockStack.push({ kind: "if", pipefail, conditionalPipefail })
        } else if ((token === "elif" || token === "else") && topBlock?.kind === "if") {
          pipefail = topBlock.pipefail
          conditionalPipefail = topBlock.conditionalPipefail
        } else if (token === "fi" && topBlock?.kind === "if") {
          blockStack.pop()
          pipefail = topBlock.pipefail
          conditionalPipefail = topBlock.conditionalPipefail
        } else if (token === "for" || token === "while" || token === "until") {
          blockStack.push({ kind: "loop", pipefail, conditionalPipefail })
        } else if (token === "done" && topBlock?.kind === "loop") {
          blockStack.pop()
          pipefail = topBlock.pipefail
          conditionalPipefail = topBlock.conditionalPipefail
        } else if (token === "{") {
          blockStack.push({ kind: "brace", pipefail, conditionalPipefail })
        } else if (token === "}" && topBlock?.kind === "brace") {
          blockStack.pop()
          pipefail = topBlock.pipefail
          conditionalPipefail = topBlock.conditionalPipefail
        }
        if (found && nest === 1) {
          if (token === "case") found.opaque = true
          if ((token === "done" || token === "fi" || token === "}") && PASSED_ON.test(src.slice(i))) found.grouped = true
        }
        activeWrapper = null
        wrapperPositionalToSkip = 0
        continue
      }

      if (activeWrapper !== null) {
        if (token === "--") {
          // Ending options does not consume timeout's required duration.
          if (activeWrapper === "git" || wrapperPositionalToSkip > 0) continue
          activeWrapper = null
          wrapperPositionalToSkip = 0
          continue
        }
        if (activeWrapper === "git") {
          const hasSub = /\$\(|`/.test(rawWord)
          if (token === "-c" || token === "-C" || token === "--git-dir" || token === "--work-tree" || token === "--config-env") {
            if (token === "--config-env") gitRefused = true
            pendingGitFlag = token
            skipNextWord = true
            continue
          }
          if (token.startsWith("-c") && token.length > 2) {
            if (hasSub || !SAFE_GIT_CONFIG.test(token.slice(2))) gitRefused = true
            continue
          }
          if (token.startsWith("-C") && token.length > 2) {
            if (hasSub || rawWord.includes("$") || ESCAPES.test(token.slice(2))) gitRefused = true
            continue
          }
          if (token.startsWith("--git-dir=")) {
            if (hasSub || rawWord.includes("$") || ESCAPES.test(token.slice("--git-dir=".length))) gitRefused = true
            continue
          }
          if (token.startsWith("--work-tree=")) {
            if (hasSub || rawWord.includes("$") || ESCAPES.test(token.slice("--work-tree=".length))) gitRefused = true
            continue
          }
          if (token.startsWith("--config-env=")) {
            gitRefused = true
            continue
          }
        }
        if (activeWrapper === "env") {
          if (token === "-S" || token === "--split-string") {
            skipNextWord = true
            scanNextWord = true
            continue
          }
          if (token.startsWith("--split-string=")) {
            const hit = scan(token.slice("--split-string=".length))
            if (hit) return hit
            continue
          }
          const envSplit = /^-[^-]*S(.*)$/.exec(token)
          if (envSplit) {
            if (envSplit[1].length > 0) {
              const hit = scan(envSplit[1])
              if (hit) return hit
            } else {
              skipNextWord = true
              scanNextWord = true
            }
            continue
          }
        }
        const valueFlags = WRAPPER_VALUE_FLAGS[activeWrapper]
        if (valueFlags && valueFlags.has(token)) {
          skipNextWord = true
          continue
        }
        if (activeWrapper === "command" && (token === "-v" || token === "-V")) {
          atCommandPos = false
          activeWrapper = null
          wrapperPositionalToSkip = 0
          continue
        }
        if (token.startsWith("-")) {
          continue
        }
        if (wrapperPositionalToSkip > 0) {
          wrapperPositionalToSkip -= 1
          continue
        }
        if (activeWrapper === "git") {
          if (token === "grep" && found) record("git grep", src.slice(wrapperAt, wrapperEnd), wrapperAt, wrapperEnd, src.slice(wrapperEnd, at))
          else if (token === "grep" && (refused || gitRefused || !isBounded("git grep", segment(), mayEdit))) return "git grep"
          atCommandPos = false
          activeWrapper = null
          continue
        }
        activeWrapper = null
      }

      const cmdName = baseCommandName(token)
      if (cmdName === "set" && !found) {
        const ahead = segment()
        const segPiped = piped || (src[ahead.end] === "|" && src[ahead.end + 1] !== "|")
        if (!segPiped) {
          const next = applySetPipefail(ahead.words, pipefail)
          if (next !== pipefail) {
            if (!next) {
              pipefail = false
              conditionalPipefail = false
            } else if (prevSep !== "||") {
              pipefail = true
              if (prevSep === "&&") conditionalPipefail = true
            }
          }
        }
      }
      if (cmdName === "cd" || cmdName === "pushd" || cmdName === "popd") {
        const {words} = segment()
        // A subshell or a pipe forgets the folder afterwards.
        folder = cmdName !== "cd" || words.length !== 1 || words[0] === "-" || level > 1 || piped ? null : place(plainName(words[0]))
        if (prevSep === "&&" || prevSep === "||") conditionalCd = true
        cdInChain = true
      }
      if (cmdName === "agent" && !found) {
        const rest = src.slice(i).trimStart()
        if (/^(?:run|check)(?:\s|$)/.test(rest) || /^[^\s;|&]*['"$`\\]/.test(rest))
          return /^(?:run|check)\s[^\n;|&]*\b(?:cargo|node --test|unittest|git diff)\b|^(?:run|check)\s*$|^[^rc]/.test(rest) ? "agent run" : "agent run other"
      }
      if (found && !COMMAND_PREFIXES.has(cmdName)) record(cmdName, src.slice(at, i), at, i, "")
      if (COMMAND_PREFIXES.has(cmdName)) {
        wrapperAt = at
        wrapperEnd = i
        wrappers.add(cmdName)
        if (cmdName === "sudo") refused = true
        if (cmdName === "xargs") redirected = true
        if (cmdName === "git") {
          gitRefused = false
          pendingGitFlag = null
        }
        activeWrapper = cmdName
        wrapperPositionalToSkip = cmdName === "timeout" || cmdName === "chrt" ? 1 : 0
        continue
      }

      if (DENIED_SHELL_COMMANDS.has(cmdName) && !found) {
        const ahead = segment()
        if (refused || !isBounded(cmdName, ahead, mayEdit) && !leave(cmdName, ahead, i))
          return !mayEdit && (ahead.writes || cmdName === "sed" && inPlace(ahead.words)) ? "write" : cmdName
        if (redirected && cmdName === "sed" && inPlace(ahead.words)) files.push(null)
        note(cmdName, ahead)
        activeWrapper = null
      }

      atCommandPos = false
    }
    if (level === 1) stages?.push({from: start, to: len, fed: piped, dir: folder})
    return null
  }

  // A scan needs the text as written, so that positions hold. It judges nothing.
  if (found) {
    if (/(?:^|[;&|\n])\s*(?:alias\s|exec\s+(?:\d*|&)[<>])/.test(command)) found.opaque = true
    scan(command)
    return {blocked: false}
  }
  const blockedCmd = scan(fillNames(command))
  if (blockedCmd) return denyInspection(blockedCmd)
  if (hidden) return denyInspection("pipe")
  if (files.includes(null)) return denyInspection("write")
  return files.length ? { blocked: false, files: files as string[] } : { blocked: false }
}

export const denyInspection = (command: string): ShellGuardResult => {
  if (command === "agent run")
    return { blocked: true, command, reason: "Runner only: use standalone bin/agent run --format cargo-test or check with authorized literal arguments." }
  if (command === "agent run other")
    return { blocked: true, command: "agent run", reason: "bin/agent run is only for cargo tests and builds. Run this command directly." }
  if (command === "write")
    return { blocked: true, command, reason: "Change files with the edit or write tool, not the shell." }
  if (command === "pipe")
    return { blocked: true, command, reason: "Run the check without a pipe, which hides its exit status. Long output is saved to a file." }
  if (TREE.has(command))
    return { blocked: true, command, reason: "Use git ls-files 'PATTERN', or name a folder to search." }
  const replacement = SEARCH.has(command) ? "find PATTERN [PATH]" : "read FILE START-END"
  return {
    blocked: true,
    command,
    reason: `Use bin/agent ${replacement} instead of ${command}. Keep required full reads in the read tool.`,
  }
}

const DISALLOWED_CARGO_ARG = /^(?:--config|--manifest|--target-dir|--lockfile|--no-run|--help|--version|--fix|--artifact-dir|--out-dir|--timings(?:$|=)|-h$|-V$|-Z|-C|\+|@)/
const DISALLOWED_NODE_TEST_ARG = /^(?:--(?:require|import|loader|experimental-loader|env-file(?:-[^=\s]*)?|test-reporter(?:-[^=\s]*)?|redirect-warnings|eval|print|check|conditions)$|-[repcC])/

// Keep authorization and execution unambiguous: no shell expansion, chains,
// quoting, redirects or wrapper options in host-mediated capture.
export const supportedCargo = (command: string): boolean => {
  if (!/^(?:bin\/run )?cargo test(?: [A-Za-z0-9_:.,=+-]+)*$/.test(command)) return false
  for (const arg of command.replace(/^bin\/run /,"").split(" ").slice(2)) {
    if (arg === "--") break
    if (DISALLOWED_CARGO_ARG.test(arg)) return false
  }
  return true
}

export const wrappedCargo = (command: string): string | undefined => {
  const check = /^bin\/agent run --format check(?: --timeout \d+(?:\.\d+)?| --force)* -- (.+)$/.exec(command)?.[1]
  if (check && supportedCheck(check)) return check
  const inner = /^bin\/agent run --format cargo-test(?: --timeout \d+(?:\.\d+)?| --force)* -- (.+)$/.exec(command)?.[1]
  return inner && supportedCargo(inner) ? inner : undefined
}

// Keep runner capture in step with the pytest adapter. A plugin, project
// override or explicit request for live/verbose output must run as written.
const supportsPytest = (args: string[]): boolean => {
  for (const [i,arg] of args.entries()) {
    if (arg === "--") break
    if (/^-[qxlfd]*[ocpsv]/.test(arg) ||
        /^--(?:override-ini|confcutdir|rootdir|pdb|verbose|show-capture|no-header)(?:=|$)/.test(arg)) return false
    const [option,value = args[i+1]] = arg.split("=")
    if (option === "--capture" && value === "no" || option === "--tb" && (value === "long" || value === "full")) return false
  }
  return true
}

export const supportedCheck = (command: string): boolean => {
  if (!/^[A-Za-z0-9_:.,=+/-]+(?: [A-Za-z0-9_:.,=+/-]+)*$/.test(command)) return false
  if (/^git diff (?:--cached --check|--check(?: HEAD)?)$/.test(command)) return true
  if (/^(?:python3 -m )?pytest(?: |$)/.test(command))
    return supportsPytest(command.split(" ").slice(command.startsWith("python3 ") ? 3 : 1))
  if (/^python3 -m unittest(?: |$)/.test(command)) return true
  if (/^node --test(?: |$)/.test(command)) {
    for (const arg of command.split(" ").slice(2)) {
      if (arg === "--") break
      const norm = arg.split("=")[0]!.replaceAll("_", "-")
      if (DISALLOWED_NODE_TEST_ARG.test(norm))
        return false
    }
    return true
  }
  if (command==="cargo fmt --check") return true
  if (!/^(?:bin\/run )?cargo (?:build|check|clippy|nextest run|metadata)(?: |$)/.test(command)) return false
  const args = command.replace(/^bin\/run /,"").split(" ")
  const sep = args.indexOf("--")
  const before = sep < 0 ? args.slice(2) : args.slice(2, sep)
  if (args[1] === "metadata" && !before.includes("--no-deps")) return false
  for (const arg of before) {
    if (DISALLOWED_CARGO_ARG.test(arg)) return false
  }
  return true
}

export const checkInspection = (tool: string, input?: Record<string, unknown>, mayEdit = false, walks?: Walk[]): ShellGuardResult => {
  if (tool === "grep" || tool === "glob") return denyInspection(tool === "grep" ? tool : "find")
  if ((tool === "shell" || tool === "bash" || tool === "execute") && typeof input?.command === "string") {
    const plain = input.command.trim().replace(/[ \t]+/g," ")
    if (supportedCargo(plain) || supportedCheck(plain) && !plain.startsWith("git diff "))
      return denyInspection("agent run")
    return checkShellCommand(input.command, mayEdit, undefined, walks)
  }
  return { blocked: false }
}

const extractParenSub = (src: string, start: number): { inner: string; end: number } => {
  let depth = 1
  let i = start
  while (i < src.length && depth > 0) {
    const c = src[i]
    if (c === "\\") {
      i += src[i + 1] === "\r" && src[i + 2] === "\n" ? 3 : 2
      continue
    }
    if (c === "$" && src[i + 1] === "'") {
      i = readAnsiCQuote(src, i + 2).end
      continue
    }
    if (c === "'") {
      i += 1
      while (i < src.length && src[i] !== "'") i += 1
      if (i < src.length) i += 1
      continue
    }
    if (c === '"') {
      i += 1
      while (i < src.length && src[i] !== '"') {
        if (src[i] === "\\") i += src[i + 1] === "\r" && src[i + 2] === "\n" ? 3 : 2
        else i += 1
      }
      if (i < src.length) i += 1
      continue
    }
    if (c === "(") depth += 1
    else if (c === ")") depth -= 1
    i += 1
  }
  const inner = depth === 0 ? src.slice(start, i - 1) : src.slice(start)
  return { inner, end: i }
}

const extractBacktickSub = (src: string, start: number): { inner: string; end: number } => {
  let i = start
  let inner = ""
  while (i < src.length && src[i] !== "`") {
    if (src[i] === "\\" && i + 1 < src.length) {
      inner += src[i + 1]
      i += 2
      continue
    }
    inner += src[i]
    i += 1
  }
  return { inner, end: i < src.length ? i + 1 : i }
}
