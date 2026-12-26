// OpenCode lists its own two skills, about itself and about reporting its bugs, in every
// request, and this harness adds one for talking with the user. Subagents never need them.
import { createHash } from "node:crypto"

const START = "<available_skills>\n"
const END = "\n</available_skills>"
// The text before the first skill, as OpenCode 2.5.1 sends it.
const INTRO = "267e87bd89b539bd22e8cd1b5fdeb783e9bd683166199a9cb3d8758da519a1c9"
// Each whole "  <skill>" block, so that a project's own version of one is kept.
const UNUSED = new Set([
  "6e7b99da22a8829b8c05485d37d39764085df3a3ee4053087b273a992cc93e94", // opencode
  "9a7b23a6aa67d251edf776792ea760f89354123332ecee5cc1897269713c3e5d", // report
  "26eaa31a598b897240ff89a4fcf436c9b4fefbc4b7011a919daf9d50abdceaf6", // grill-me
])
const SKILL = /^ {2}<skill>\n[\s\S]*?\n {2}<\/skill>(?:\n|$)/

type Part = {type?: string; text?: unknown}

const hashCache = new Map<string, string>()
const hash = (text: string): string => {
  const cached = hashCache.get(text)
  if (cached !== undefined) return cached
  const digest = createHash("sha256").update(text).digest("hex")
  if (hashCache.size >= 64) hashCache.clear()
  hashCache.set(text, digest)
  return digest
}

/** Whether the list holds known skills and nothing else, not even text between them. */
const onlyUnused = (list: string): boolean => {
  let rest = list
  while (rest) {
    const block = SKILL.exec(rest)?.[0]
    if (!block || !UNUSED.has(hash(block.replace(/\n$/, "")))) return false
    rest = rest.slice(block.length)
  }
  return list.length > 0 && !list.endsWith("\n")
}

/** Removes the skill list if it holds only skills that subagents never need. True if it did. */
export function dropHostSkills(system: unknown): boolean {
  if (!Array.isArray(system) || Object.isFrozen(system)) return false
  const at = system.findIndex((part: Part) => typeof part?.text === "string" && part.text.includes(END))
  if (at < 0) return false
  const text = system[at].text as string
  const from = text.indexOf(START) + START.length
  const to = text.indexOf(END)
  if (from < START.length || to < from || hash(text.slice(0, from)) !== INTRO || !onlyUnused(text.slice(from, to))) return false
  system[at] = {...system[at], text: text.slice(to + END.length).trimStart()}
  return true
}
