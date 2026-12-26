// Cargo checks as agents write them: plain, behind "| tail", after "cd" or "&&". A refusal costs a step
// and a pipe hides the exit status, so each runs through bin/agent, which reports the status itself.
import { execFileSync } from "node:child_process"
import { existsSync, readFileSync, statSync } from "node:fs"
import path from "node:path"
import { readGitHeadQuick } from "./harness-head.ts"
import { checkShellCommand, fillNames, supportedCargo, supportedCheck, type Stage } from "./shell-guard.ts"

const EDITING = new Set(["worker", "runner"])
const CARGO = /^\s*((?:[A-Za-z_]\w*=[\w./:,@+-]*[ \t]+)*)(?:timeout[ \t]+(\d+(?:\.\d+)?)s?[ \t]+)?(cargo[ \t][^\n]*?)(?:[ \t]+2>&1)?\s*$/
const WRAPPER = /\bbin\/agent (?:run|check)[ \t]+(?:--(?:raw|force|(?:format|timeout)(?:=|[ \t]+)\S+)[ \t]+)*(?:--[ \t]+)?(?=[^-\s])/g
const CAPTURED = /^(?:bin\/run )?cargo\b|^node --test\b|\bunittest\b|^(?:python3 -m )?pytest\b|^git diff\b/
// Filters that only shorten the output. The digest is short already.
const SHORTENS = /^\s*(?:tail|head)(?:\s+-?[\w=-]+)*\s*$/
// Output the agent asked to see, not only whether the check passed.
const WANTED = /\s(?:--nocapture|--no-capture|--show-output|--list|--message-format\S*|--verbose|-v+)(?:\s|$)/
// These may stop reading early or find nothing, which would look like a failed check.
const MISLEADS = /\|&?\s*(?:[ef]?grep|rg|head|sed|awk)\b/

export type Plan = {
  command: string
  // The same text without the checks that run through bin/agent, for the guard to judge.
  rest: string
  // Each check needs the permission it would need alone, and as written with "NAME=value" or "timeout" before it.
  checks: string[]
}

const plain = (text: string): string => text.trim().replace(/[ \t]+/g, " ")
const buildsCode = (check: string): boolean =>
  !check.startsWith("bin/run") && (supportedCargo(check) || supportedCheck(check) && /^cargo (?:build|check|clippy|nextest) ?/.test(check))

/** The capture form of a check that a runner wrote plainly: the same check, one receipt. */
export const captureForm = (command: string): string | undefined => {
  const [, options, written = ""] = /^(?:bin\/agent run((?: --(?:format|timeout) \S+| --force)*) -- )?(.+)$/.exec(plain(command)) ?? []
  const check = written.replace(/(?: 2>&1)?(?: \|&? (?:tail|head)(?: -?[\w=-]+)*)*$/, "")
  if (options === undefined && WANTED.test(check)) return
  const timeout = / --timeout \d+(?:\.\d+)?/.exec(options ?? "")?.[0] ?? ""
  const format = supportedCargo(check) ? "cargo-test" : supportedCheck(check) ? "check" : undefined
  const force = / --force\b/.test(options ?? "") ? " --force" : ""
  return format && `bin/agent run --format ${format}${timeout}${force} -- ${check}`
}

const boundCache = new Map<string, {head: string | null; mtimeMs: number; checks: string[]}>()

/** Commands the project committed as checks, for tools the forms above do not cover. Literal words only. */
const boundChecks = (root: string): string[] => {
  const file = path.join(root, ".agent-checks.json")
  let mtimeMs: number
  try { mtimeMs = statSync(file).mtimeMs } catch { boundCache.delete(root); return [] }
  const head = readGitHeadQuick(root)
  const hit = boundCache.get(root)
  if (hit && hit.head === head && hit.mtimeMs === mtimeMs) return hit.checks
  let checks: string[] = []
  try {
    const text = execFileSync("git", ["-C", root, "show", "HEAD:.agent-checks.json"],
      {encoding: "utf8", timeout: 2000, stdio: ["ignore", "pipe", "ignore"]})
    const parsed = JSON.parse(text)
    if (Array.isArray(parsed?.checks)) {
      checks = (parsed.checks as {run?: unknown}[]).flatMap(({run}) =>
        Array.isArray(run) && run.length > 0 && run.every(word => typeof word === "string" && /^[\w./:,@+=-]+$/.test(word))
          ? [run.join(" ")] : [])
    }
  } catch { /* Missing from HEAD or invalid JSON: no bound checks. */ }
  if (boundCache.size >= 32) boundCache.clear()
  boundCache.set(root, {head, mtimeMs, checks})
  return checks
}
const BOUND = /^(AGENT_FORCE=1 )?(?:bin\/agent (?:run --format check|check)( --force)? -- )?(.+)$/

/** A committed check, plain or wrapped, runs through bin/agent so that a pass is stored. */
const boundPlan = (command: string, role: string, root: string): Plan | undefined => {
  const [, env = "", flag = "", inner = ""] = BOUND.exec(plain(command)) ?? []
  // The worker's built-in capture only accepts Cargo. Keep test runners plain
  // even if an otherwise unsupported invocation is also a committed check.
  if (role === "worker" && /^(?:node --test|python3 -m unittest|(?:python3 -m )?pytest)(?: |$)/.test(inner)) return
  if (supportedCargo(inner) || supportedCheck(inner) || !boundChecks(root).includes(inner)) return
  const agent = path.join(root, "bin/agent")
  if (!existsSync(agent)) return
  const quoted = `'${agent.replaceAll("'", `'\\''`)}'`
  const run = role === "runner"
    ? `${quoted} run --format check${env || flag ? " --force" : ""} -- ${inner}`
    : `${env}AGENT_ROLE=${role} ${quoted} check${flag} -- ${inner}`
  // Permission is asked for the command itself, and for a runner also for its capture.
  const capture = `bin/agent run --format check${env || flag ? " --force" : ""} -- ${inner}`
  return {command: run, rest: "true", checks: role === "runner" ? [inner, capture] : [inner]}
}

/** Whether Cargo would take every crate of a workspace. */
const wholeWorkspace = (dir: string, check: string): boolean => {
  if (/ (?:-p|--package)(?:[ =]|$)/.test(check)) return false
  if (/ --(?:workspace|all)(?: |$)/.test(check)) return true
  for (let at = dir; ; at = path.dirname(at)) {
    try {
      const manifest = readFileSync(path.join(at, "Cargo.toml"), "utf8")
      return /^\s*\[workspace\b/m.test(manifest) && !/^\s*\[package\]/m.test(manifest)
    } catch { /* Cargo looks in the folder above too. */ }
    if (at === path.dirname(at)) return false
  }
}

/** How to run a command that holds checks. Throws where a worker would check the whole workspace. */
export function planChecks(command: string, {role, root, cwd = root, shell = process.env.SHELL ?? "bash"}:
  {role: unknown; root: string; cwd?: string; shell?: string}): Plan {
  const editing = EDITING.has(String(role))
  const own = editing ? boundPlan(command, String(role), root) : undefined
  if (own) return own
  const capture = role === "runner" ? captureForm(command) : undefined
  if (capture) return {command: capture, rest: capture, checks: []}
  let text = command
  // "bin/agent run" takes checks only. Around anything else it goes; around a check, the form below replaces it.
  const wrapper = text.match(WRAPPER)
  if (wrapper?.length === 1) {
    const at = text.indexOf(wrapper[0])
    const inner = text.slice(at + wrapper[0].length)
    const verdict = checkShellCommand(text)
    if (verdict.blocked && verdict.command === "agent run" && (editing || !CAPTURED.test(inner))) {
      // The wrapper goes, its --force (and --timeout for re-wrapped cargo checks) stays.
      const timeout = editing && /^cargo\b/.test(inner) ? / --timeout(?:=|\s+)(\d+(?:\.\d+)?)\b/.exec(wrapper[0])?.[1] : undefined
      text = text.slice(0, at) + (/ --force\b/.test(wrapper[0]) ? "AGENT_FORCE=1 " : "") + (timeout ? `timeout ${timeout} ` : "") + inner
    }
  }
  if (!editing) return {command: text, rest: text, checks: []}
  if (role !== "runner" && supportedCheck(plain(text)) && !buildsCode(plain(text)))
    return {command: text, rest: "true", checks: []}

  const plan: Plan = {command: "", rest: "", checks: []}
  let done = 0
  const add = (upTo: number, run = text.slice(done, upTo), rest = run) => {
    plan.command += run
    plan.rest += rest
    done = upTo
  }
  const stages: Stage[] = []
  const agent = path.join(root, "bin/agent")
  // Places in the text only hold if the scanner read the text itself.
  if (fillNames(text) === text && existsSync(agent)) checkShellCommand(text, true, stages)
  for (const [i, stage] of stages.entries()) {
    const [, env = "", timeout, inner = ""] = CARGO.exec(text.slice(stage.from, stage.to)) ?? []
    const check = plain(inner)
    if (stage.fed || !buildsCode(check)) continue
    const dir = stage.dir === null ? null : path.resolve(cwd, stage.dir)
    if (role !== "runner" && dir && wholeWorkspace(dir, check))
      throw new Error(`Name the crate: ${check.split(" ").slice(0, 2).join(" ")} -p NAME. The runner checks the whole workspace.`)
    let last = i
    while (stages[last + 1]?.fed) last += 1
    const filters = stages.slice(i + 1, last + 1).map(({from, to}) => text.slice(from, to))
    const raw = WANTED.test(check) || filters.some(filter => !SHORTENS.test(filter))
    // A filter stays if it selects. The status then comes on standard error, past the filter.
    const kept = raw && filters.length > 0
    const run = [`${env}AGENT_ROLE=${role}`, dir === root ? "bin/agent" : `'${agent.replaceAll("'", `'\\''`)}'`, "check",
      ...(raw ? ["--raw"] : []), ...(timeout ? ["--timeout", timeout] : []), "--", check]
    add(stage.from)
    add(kept ? stages[i + 1]!.from : stages[last]!.to, ` ${run.join(" ")} ${kept ? "|" : ""}`, ` true ${kept ? "|" : ""}`)
    const written = plain(text.slice(stage.from, stage.to)).replace(/ 2>&1$/, "")
    plan.checks.push(check, ...(written === check ? [] : [written]))
  }
  add(text.length)
  // Other forms of a piped check, such as one with quotes. Plain sh may not know the option and would stop there.
  const verdict = checkShellCommand(plan.rest, true)
  if (verdict.blocked && verdict.command === "pipe" && !MISLEADS.test(plan.rest) && /(?:^|\/)(?:ba|z|k)sh$/.test(shell)) {
    plan.command = `set -o pipefail; ${plan.command}`
    plan.rest = `set -o pipefail; ${plan.rest}`
  }
  if (plan.checks.length) plan.command = plan.command.trim()
  return plan
}
