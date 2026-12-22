const SEARCH = new Set(["rg", "grep", "egrep", "fgrep", "ag", "ack", "git grep","zgrep","ripgrep"])
const TREE = new Set(["find", "fd", "tree"])
export const DENIED_SHELL_COMMANDS = new Set([
  ...SEARCH, ...TREE, "cat", "sed", "head", "tail", "less", "more", "bat", "nl", "tac", "batcat", "zcat", "gsed",
])

type Segment = {
  words: string[]
  // Input comes from a pipe, a redirect or xargs, so no file operand is needed.
  fed: boolean
  writes: boolean
  // Files named after ">". null: not a plain name.
  targets: (string | null)[]
}

// Printing or deleting lines, and plain substitutions. Every other sed script is refused: "w" writes a
// file and "e" runs a command, also as flags of "s", so an unescaped delimiter must end each part.
const ADDRESS = String.raw`(?:\d+|\$|\/(?:[^\/\\\n]|\\.)+\/)`
const SED_SCRIPT = new RegExp(String.raw`^(?:${ADDRESS}(?:,(?:${ADDRESS}|\+\d+))?)?[pdq]$|^s([/|#,])(?:(?!\1)[^\n\\]|\\.)*\1(?:(?!\1)[^\n\\]|\\.)*\1g?$`)
const CHECK = /(?:^|\s)cargo (?:test|build|check|clippy|nextest|fmt)(?:[\s)]|$)/
const PIPEFAIL = /(?:^|[\n;&(])\s*set -\w*o pipefail\b/

// Folders that may hold what Git ignores, or lie outside the checkout.
const WIDE = /^(?:(?:\.{1,2}\/*)+|\/*|~.*|\*)$/

const isRecursive = (words: string[]): boolean =>
  words.some(word => /^-[a-zA-Z]*[rR]|^--(?:recursive|dereference-recursive|directories)/.test(word))

/** What grep searches: its words without options, their values and the pattern. */
const grepOperands = (words: string[]): string[] => {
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
const isBounded = (command: string, {words, fed, writes}: Omit<Segment, "targets">, mayEdit: boolean): boolean => {
  if (writes && !mayEdit) return false
  const flags = words.filter(word => word.startsWith("-") && word.length > 1)
  const plain = words.filter(word => !word.startsWith("-"))
  const has = (pattern: RegExp) => flags.some(flag => pattern.test(flag))
  if (command === "find" || command === "fd") {
    if (has(/^-(?:exec|ok|delete|fprint|fls)|^--exec|^-[a-zA-Z]*[xX]$/)) return false
    if (command === "fd") return true
    const depth = Number(words[words.indexOf("-maxdepth") + 1])
    return words.includes("-maxdepth") && depth <= 2 || words.length > 0 && !/^(?:-|\.{0,2}\/*$|~)/.test(words[0])
  }
  if (!fed && plain.length === 0) return false
  if (command === "cat" || command === "nl" || command === "head") return true
  if (command === "tail") return !has(/^-[a-zA-Z0-9]*[fF]|^--(?:follow|retry)/)
  if (command === "sed") {
    if (mayEdit && inPlace(words)) return true
    if (has(/^(?!-(?:[nErsu]+|e)$|--(?:quiet|silent|regexp-extended)$)/)) return false
    const scripts = words.includes("-e") ? words.filter((_, i) => words[i - 1] === "-e") : plain.slice(0, 1)
    return (fed || plain.length > scripts.length) && scripts.length > 0 && scripts.every(script => script.split(";").every(part => SED_SCRIPT.test(part.trim())))
  }
  if (["rg", "ripgrep", "git grep"].includes(command))
    return !has(/^--(?:pre|hostname-bin|no-ignore|open-files|unrestricted)|^-[a-zA-Z]*[uO]/)
  if (["grep", "egrep", "fgrep"].includes(command)) {
    if (fed) return true
    const operands = grepOperands(words)
    return operands.length > 0 && !(isRecursive(words) && operands.some(word => WIDE.test(word)))
  }
  return false
}

const plainName = (word: string): string | null => {
  const name = /^'([^']+)'$|^"([^"]+)"$|^([^'"]+)$/.exec(word)
  const text = name?.[1] ?? name?.[2] ?? name?.[3]
  return text && !/[$`*?[\]{}~\\\n]/.test(text) ? text : null
}

// Fills in names the command itself sets once to a plain path, as in "F=src/a.py; sed -i s/a/b/ $F".
// A name mentioned in any other way could hold something else by then, so it stays unknown.
export const fillNames = (command: string): string => {
  let text = command
  const seen = new Set<string>()
  for (const [, name, value] of command.matchAll(/(?<=^|[\n;]|&&)[ \t]*([A-Za-z_]\w*)=([\w./@+-]+)[ \t]*(?=[\n;]|&&)/g)) {
    if (seen.has(name)) continue
    seen.add(name)
    const mentions = command.match(new RegExp(`(?<![\\w$])(?<!\\$\\{)${name}(?!\\w)|\\$\\{[!#]?${name}(?!\\})`, "g"))
    if (mentions?.length !== 1) continue
    text = text.replace(new RegExp(`(?<![\\\\'])\\$(?:${name}(?!\\w)|\\{${name}\\})`, "g"), () => value)
  }
  return text
}

const inPlace = (words: string[]): boolean => words.some(word => /^(?:-[nErsuz]*i|--in-place)/.test(word))

// Lines that hand their heredoc to a shell. Everywhere else a heredoc is text.
const RUNS_SHELL = /(?:^|[\s/|;&(])(?:(?:ba|da|k|z)?sh|ssh|eval|source)(?=[\s;|&]|$)/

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
export const checkShellCommand = (command: string, mayEdit = false, stages?: Stage[], walks?: Walk[]): ShellGuardResult => {
  if (!command || typeof command !== "string") return { blocked: false }

  const files: (string | null)[] = []
  // Where "cd" has led so far, relative to the start. null: unknown.
  let folder: string | null = ""
  // How many subshells and substitutions deep.
  let level = 0
  // A pipe reports its last command's status, so it hides whether a check passed.
  let hidden = false
  const place = (name: string | null): string | null =>
    name?.startsWith("/") ? name : name === null || folder === null ? null : folder === "" ? name : `${folder}/${name}`
  const note = (command: string, ahead: Segment): void => {
    files.push(...ahead.targets.map(place))
    if (command !== "sed" || !inPlace(ahead.words)) return
    const operands = ahead.words.filter((word, i) => !word.startsWith("-") && !/^-[ef]$/.test(ahead.words[i - 1] ?? ""))
    const named = ahead.words.some(word => /^(?:-[ef]|--expression|--file)/.test(word)) ? operands : operands.slice(1)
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
    const hit = scanText(src)
    level = outer
    return hit
  }

  const scanText = (src: string): string | null => {
    const floor = level
    let i = 0
    const len = src.length
    let atCommandPos = true
    let activeWrapper: string | null = null
    let wrapperPositionalToSkip = 0
    let skipNextWord = false
    let piped = false
    // Under sudo, or with output redirected before the command name.
    let refused = false
    let start = 0
    let source = ""
    let redirected = false
    let line = 0
    let heredocs: Heredoc[] = []

    const readWord = (): { token: string; quoted: boolean; quotedBeforeEq: boolean; seenEq: boolean; hit: string | null } => {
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
          if (!seenEq) quotedBeforeEq = true
          if (i + 1 < len) {
            token += src[i + 1]
            i += 2
          } else {
            i += 1
          }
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
            if (src[i] === "\\" && i + 1 < len) {
              token += src[i + 1]
              i += 2
              continue
            }
            if (src[i] === "$" && src[i + 1] === "(") {
              const sub = extractParenSub(src, i + 2)
              const hit = scan(sub.inner)
              if (hit) return { token, quoted, quotedBeforeEq, seenEq, hit }
              i = sub.end
              continue
            }
            if (src[i] === "`") {
              const sub = extractBacktickSub(src, i + 1)
              const hit = scan(sub.inner)
              if (hit) return { token, quoted, quotedBeforeEq, seenEq, hit }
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
          const hit = scan(sub.inner)
          if (hit) return { token, quoted, quotedBeforeEq, seenEq, hit }
          i = sub.end
          continue
        }

        if (c === "`") {
          const sub = extractBacktickSub(src, i + 1)
          const hit = scan(sub.inner)
          if (hit) return { token, quoted, quotedBeforeEq, seenEq, hit }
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

    // Reads ahead to the end of this command. The caller still scans the same text for substitutions.
    const segment = (): Segment => {
      const from = i
      const words: string[] = []
      let fed = piped || redirected
      let writes = false
      const targets: (string | null)[] = []
      while (i < len && (!/[\n;|&)]/.test(src[i]) || src.startsWith("&>", i))) {
        if (isWhitespace(src[i])) { i += 1; continue }
        const redirect = /^(?:\d*|&)([<>])([<>&|]*)\s*((?:'[^'\n]*'|"[^"\n]*"|[^\s;|)'"])*)/.exec(src.slice(i))
        if (redirect) {
          if (redirect[1] === "<") fed = true
          else if (redirect[3] !== "/dev/null" && !(redirect[2] === "&" && /^\d$/.test(redirect[3]))) {
            writes = true
            targets.push(plainName(redirect[3]))
          }
          i += redirect[0].length
          continue
        }
        const at = i
        words.push(readWord().token)
        if (i === at) i += 1
      }
      i = from
      return {words, fed, writes, targets}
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
        if (ch === "|" && src[i + 1] !== ch && CHECK.test(source)) hidden = true
        if ((ch === "|" || ch === "&") && src[i + 1] === ch) {
          i += 2
          piped = false
        } else {
          piped = ch === "|" || ch === "\n" && piped && source.trim() === ""
          i += ch === "|" && src[i + 1] === "&" ? 2 : 1
        }
        if (ch === "(") level += 1
        start = i
        redirected = refused = false
        atCommandPos = true
        activeWrapper = null
        wrapperPositionalToSkip = 0
        skipNextWord = false
        continue
      }

      if (ch === ")") {
        i += 1
        level = Math.max(floor, level - 1)
        atCommandPos = false
        activeWrapper = null
        wrapperPositionalToSkip = 0
        skipNextWord = false
        continue
      }

      // Handle redirections with optional leading fd digits: e.g. < file, > /dev/null, 2>/dev/null, 2>&1
      let redirPos = i
      while (redirPos < len && isDigit(src[redirPos])) redirPos += 1
      if (redirPos < len && (src[redirPos] === ">" || src[redirPos] === "<")) {
        const op = src[redirPos]
        if (op === "<") redirected = true
        // Written before the command name, as in "> file cat x".
        else if (atCommandPos && !/^>[>|]?\s*(?:\/dev\/null|&\d)/.test(src.slice(redirPos))) refused = true
        const heredoc = op === "<" && /^<<(-?)(?!<)\s*(?:'([^'\n]*)'|"([^"\n]*)"|(\\?)([^\s;|&<>()]+))/.exec(src.slice(redirPos))
        if (heredoc) heredocs.push({end: heredoc[2] ?? heredoc[3] ?? heredoc[5], tabs: heredoc[1] === "-", quoted: heredoc[5] === undefined || heredoc[4] !== ""})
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

      const word = readWord()
      if (word.hit) return word.hit
      const { token, quoted, quotedBeforeEq, seenEq } = word

      if (token.length === 0) continue

      if (skipNextWord) {
        skipNextWord = false
        continue
      }

      if (!atCommandPos) {
        continue
      }

      // Env assignment (e.g. FOO=1, FOO="1", FOO='1'): only valid if the NAME= prefix itself wasn't quoted.
      if (!quotedBeforeEq && seenEq && isEnvAssignment(token)) {
        continue
      }

      if (!quoted && SHELL_KEYWORDS.has(token)) {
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
          if (token === "grep" && (refused || !isBounded("git grep", segment(), mayEdit))) return "git grep"
          atCommandPos = false
          activeWrapper = null
          continue
        }
        activeWrapper = null
      }

      const cmdName = baseCommandName(token)
      if (cmdName === "cd" || cmdName === "pushd" || cmdName === "popd") {
        const {words} = segment()
        // A subshell or a pipe forgets the folder afterwards.
        folder = cmdName !== "cd" || words.length !== 1 || words[0] === "-" || level > 1 || piped ? null : place(plainName(words[0]))
      }
      if (cmdName === "agent") {
        const rest = src.slice(i).trimStart()
        if (/^(?:run|check)(?:\s|$)/.test(rest) || /^[^\s;|&]*['"$`\\]/.test(rest))
          return /^(?:run|check)\s[^\n;|&]*\b(?:cargo|node --test|unittest|git diff)\b|^(?:run|check)\s*$|^[^rc]/.test(rest) ? "agent run" : "agent run other"
      }
      if (COMMAND_PREFIXES.has(cmdName)) {
        if (cmdName === "sudo") refused = true
        if (cmdName === "xargs") redirected = true
        activeWrapper = cmdName
        wrapperPositionalToSkip = cmdName === "timeout" ? 1 : 0
        continue
      }

      if (DENIED_SHELL_COMMANDS.has(cmdName)) {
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

  const blockedCmd = scan(fillNames(command))
  if (blockedCmd) return denyInspection(blockedCmd)
  if (hidden && !PIPEFAIL.test(command)) return denyInspection("pipe")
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

// Keep authorization and execution unambiguous: no shell expansion, chains,
// quoting, redirects or wrapper options in host-mediated capture.
export const supportedCargo = (command: string): boolean => {
  if (!/^(?:bin\/run )?cargo test(?: [A-Za-z0-9_:.,=+-]+)*$/.test(command)) return false
  for (const arg of command.replace(/^bin\/run /,"").split(" ").slice(2)) {
    if (arg === "--") break
    if (/^(?:--config|--manifest|--target-dir|--lockfile|--no-run|--help|--version|--fix|--artifact-dir|--out-dir|-h$|-Z|-C|\+|@)/.test(arg)) return false
  }
  return true
}

export const wrappedCargo = (command: string): string | undefined => {
  const check = /^bin\/agent run --format check(?: --timeout \d+(?:\.\d+)?)? -- (.+)$/.exec(command)?.[1]
  if (check && supportedCheck(check)) return check
  const inner = /^bin\/agent run --format cargo-test(?: --timeout \d+(?:\.\d+)?)? -- (.+)$/.exec(command)?.[1]
  return inner && supportedCargo(inner) ? inner : undefined
}

export const supportedCheck = (command: string): boolean => {
  if (!/^[A-Za-z0-9_:.,=+/-]+(?: [A-Za-z0-9_:.,=+/-]+)*$/.test(command)) return false
  if (/^git diff (?:--cached --check|--check(?: HEAD)?)$/.test(command)) return true
  if (/^(?:node --test|python3 -m unittest)(?: |$)/.test(command)) return true
  if (command==="cargo fmt --check") return true
  if (!/^(?:bin\/run )?cargo (?:build|check|clippy|nextest run|metadata(?=.* --no-deps(?: |$)))(?: |$)/.test(command)) return false
  return !/ (?:--config|--manifest|--target-dir|--lockfile|--no-run|--help|--version|--fix|--artifact-dir|--out-dir|-h|-Z|-C|\+)/.test(command)
}

export const checkInspection = (tool: string, input?: Record<string, unknown>, mayEdit = false, walks?: Walk[]): ShellGuardResult => {
  if (tool === "grep" || tool === "glob") return denyInspection(tool === "grep" ? tool : "find")
  if ((tool === "shell" || tool === "bash") && typeof input?.command === "string") {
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
      i += 2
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
        if (src[i] === "\\") i += 2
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
