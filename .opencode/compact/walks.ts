// "cd src; grep -rn X ." searches one folder, just as "grep -rn X src" does. From the top of a checkout the
// same search would also read what Git ignores, such as build output, so those folders are left out.
import { execFile } from "node:child_process"
import { existsSync, realpathSync, statSync } from "node:fs"
import path from "node:path"
import { denyInspection, fillNames, type Walk } from "./shell-guard.ts"

const PLAIN = /^[\w.@+-]+$/
const MOST_NAMES = 40

const names = (dir: string, args: string[]): Promise<string[]> => new Promise((resolve, reject) =>
  execFile("git", ["-C", dir, "ls-files", "-z", ...args], {encoding: "utf8", timeout: 5000, maxBuffer: 1 << 27},
    (error, out) => error ? reject(error) : resolve(out.split("\0"))))

const isFolder = (name: string): boolean => {
  try { return statSync(name).isDirectory() } catch { return false }
}

const real = (dir: string): string => {
  try { return realpathSync(dir) } catch { return path.resolve(dir) }
}

const checkout = (dir: string): string | null => {
  for (let at = real(dir); ; at = path.dirname(at)) {
    if (existsSync(path.join(at, ".git"))) return at
    if (at === path.dirname(at)) return null
  }
}

/** Runs the searches that the guard left open. Throws its refusal where one would leave the checkout or read without a limit. */
export async function boundWalks(command: string, walks: readonly Walk[], {cwd, judged = command}: {cwd: string; judged?: string}):
  Promise<{command: string; skipped: string[]}> {
  const refuse = (): never => { throw new Error((denyInspection("grep") as {reason: string}).reason) }
  // Places in the text only hold if the guard read the text that will run.
  const fixed = command === judged && fillNames(command) === command
  const top = checkout(cwd)
  const all = new Set<string>()
  let text = command
  for (const walk of [...walks].sort((a, b) => b.at - a.at)) {
    const ignored = new Set<string>()
    const kept = new Set<string>()
    let whole = false
    for (const dir of walk.dirs) {
      if (dir === null) return refuse()
      // After a "cd" that fails, the search runs where it started.
      const asked = path.resolve(cwd, dir)
      const at = real(isFolder(asked) ? asked : cwd)
      const home = checkout(at)
      if (!home || !top || (at !== top && !at.startsWith(top + path.sep))) return refuse()
      whole ||= home === at
      const [skip, keep] = await Promise.all([names(at, ["--others", "--ignored", "--exclude-standard", "--directory"]),
        names(at, ["--cached", "--others", "--exclude-standard"])]).catch(refuse)
      for (const name of skip) if (name.endsWith("/")) ignored.add(path.basename(name))
      for (const name of keep) for (const part of path.dirname(name).split("/")) kept.add(part)
    }
    // grep leaves folders out by name only, so a name that also holds files of the project has to stay in.
    const skip = [...ignored].filter(name => PLAIN.test(name) && !kept.has(name)).sort()
    const left = skip.length < ignored.size || skip.length > MOST_NAMES || !fixed
    if (left && whole && !walk.typed) return refuse()
    if (!fixed) continue
    const flags = [...(whole ? [".git"] : []), ...skip.slice(0, MOST_NAMES)].map(name => ` --exclude-dir=${name}`)
    text = text.slice(0, walk.at) + flags.join("") + text.slice(walk.at)
    for (const name of skip.slice(0, MOST_NAMES)) all.add(name)
  }
  return {command: text, skipped: [...all].sort()}
}
