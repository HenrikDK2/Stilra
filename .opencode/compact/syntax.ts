// Tells the model when its own edit just broke a file's syntax. Parses only: project
// code never runs. Any doubt (no parser, slow, large, already broken) means silence.
import { spawn } from "node:child_process"
import { readFile, stat } from "node:fs/promises"
import path from "node:path"

const MAX_BYTES = 512 * 1024
const MAX_FILES = 8
const LIMIT_MS = 5000
const SAFE_ENV_KEYS = ["PATH", "HOME", "LD_LIBRARY_PATH", "TMPDIR", "LANG", "LC_ALL"] as const
const PYTHON = `import ast,sys,warnings
warnings.simplefilter("ignore")
try: ast.parse(sys.stdin.buffer.read())
except SyntaxError as e: print("SYNTAX",e.lineno or 0,e.msg)
`
type Parser = (text: string) => string | null | Promise<string | null>

function safeEnv(): Record<string, string> {
  const env: Record<string, string> = { PATH: process.env.PATH ?? "" }
  for (const key of SAFE_ENV_KEYS) {
    const val = process.env[key]
    if (val !== undefined) env[key] = val
  }
  return env
}

// Run a parser on standard input. Resolves to its output, or null if it could not finish.
function pipe(command: string, args: string[], text: string): Promise<string | null> {
  return new Promise(resolve => {
    // Strip BASH_ENV/ENV/CDPATH/PYTHON* so shell/python startup files cannot run.
    const child = spawn(command, args, { env: safeEnv(), stdio: ["pipe", "pipe", "pipe"], timeout: LIMIT_MS, killSignal: "SIGKILL" })
    let output = ""
    const collect = (chunk: Buffer) => { if (output.length < 4096) output += chunk.toString() }
    child.stdout.on("data", collect)
    child.stderr.on("data", collect)
    child.stdin.on("error", () => {})
    child.on("error", () => resolve(null))
    child.on("close", code => resolve(code === null ? null : output))
    child.stdin.end(text)
  })
}

const python: Parser = async text => {
  const found = /^SYNTAX (\d+) (.+)/.exec(await pipe("python3", ["-I", "-c", PYTHON], text) ?? "")
  return found ? `${found[1]} ${found[2]}` : null
}

const shell = (name: string): Parser => async text => {
  const found = /(?:line )?(\d+): (?:(?:line )?\d+: )?(.*(?:syntax error|unexpected|unterminated).*)/i
    .exec(await pipe(name, ["-n"], text) ?? "")
  return found ? `${found[1]} ${found[2]}` : null
}

const script = (loader: string): Parser => text => {
  const Transpiler = (globalThis as any).Bun?.Transpiler
  if (!Transpiler || text.includes("@flow")) return null
  try {
    new Transpiler({ loader }).scan(text)
    return null
  } catch (error: any) {
    const first = error?.position ? error : error?.errors?.[0]
    return first?.position?.line ? `${first.position.line} ${first.message}` : null
  }
}

function parser(file: string, text: string): Parser | null {
  const name = /\.([a-z]+)$/i.exec(path.basename(file))?.[1]?.toLowerCase() ?? ""
  if (name === "py" || name === "pyi") return python
  if (/^[cm]?ts$/.test(name)) return script("ts")
  if (name === "tsx") return script("tsx")
  if (/^[cm]?jsx?$/.test(name)) return script("jsx")
  const interpreter = /^#!\s*\S*?(?:\/env\s+)?(?:\S*\/)?(python3?|bash|sh)\b/.exec(text)?.[1]
  if (name === "bash" || (name === "sh" && !interpreter)) return shell("bash")
  if (name && name !== "sh") return null
  return interpreter?.startsWith("python") ? python : interpreter ? shell(interpreter) : null
}

/** The first syntax error as "LINE message", or null when there is none or it is unknown. */
export async function syntaxError(file: string, text: string): Promise<string | null> {
  try {
    return await parser(file, text)?.(text) ?? null
  } catch { return null }
}

/** Files an editing call is about to change, relative to the project root. */
export function editedFiles(tool: string, input: Record<string, unknown> | undefined): string[] {
  if (tool === "edit" || tool === "write") {
    const file = input?.path ?? input?.filePath
    return typeof file === "string" && file ? [file] : []
  }
  if ((tool !== "patch" && tool !== "apply_patch") || typeof input?.patchText !== "string") return []
  const files = Array.from(input.patchText.matchAll(/^\*\*\* (?:Add File|Update File|Move to): (.+)$/gm), found => found[1].trim())
  return Array.from(new Set(files)).slice(0, MAX_FILES)
}

/** Source files a shell command names, if it looks as if it changes any. */
export function shellEdits(command: unknown): string[] {
  if (typeof command !== "string" || !/(?:^|[^-=<>\d&]|(?:^|[\s;|&(])1)>{1,2}(?!\s*(?:&|\/dev\/null))|\bsed\s(?:.*\s)?(?:-[nErsuz]*i|--in-place)|\bwrite(?:_text|_bytes|File\w*)?\s*\(|\btee\b|\b(?:perl|ruby)\s+-\w*i/m.test(command)) return []
  const names = command.match(/(?:[\w@.-]*\/)*[\w@.-]+\.(?:pyi?|[cm]?[jt]sx?|sh|bash)(?![\w/.-])/g) ?? []
  return Array.from(new Set(names)).slice(0, MAX_FILES)
}

async function read(file: string): Promise<string | null> {
  try {
    const info = await stat(file)
    return info.isFile() && info.size <= MAX_BYTES ? await readFile(file, "utf8") : null
  } catch { return null }
}

export type Before = ReadonlyMap<string, string | null>
export async function snapshot(root: string, files: string[]): Promise<Before> {
  return new Map(await Promise.all(files.map(async file => [file, await read(path.resolve(root, file))] as const)))
}

/** One line per file that parsed before the edit, or is new, and no longer parses. */
export async function newErrors(root: string, before: Before): Promise<string> {
  const lines = await Promise.all(Array.from(before, async ([file, old]) => {
    const text = await read(path.resolve(root, file))
    if (text === null || text === old) return ""
    const error = await syntaxError(file, text)
    if (!error || (old !== null && await syntaxError(file, old))) return ""
    const [, line, message] = /^(\d+) (.*)$/.exec(error) ?? []
    return line ? `new syntax error: ${file}:${line} ${message.slice(0, 200)}` : ""
  }))
  return lines.filter(Boolean).join("\n")
}
