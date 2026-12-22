// OpenCode lists its own two skills, about itself and about reporting its bugs, in every
// request. Subagents never need them.
import { createHash } from "node:crypto"

const END = "</available_skills>"
// The whole block as OpenCode 2.5.1 sends it when a project adds no skill of its own.
const HOST_ONLY = "a6481506de228d29ae0ca7a4b038d6c1e978636bdefe25ad7a30c626ac273508"

type Part = {type?: string; text?: unknown}

/** Removes the skill list if it holds only the host's own skills. True if it did. */
export function dropHostSkills(system: unknown): boolean {
  if (!Array.isArray(system) || Object.isFrozen(system)) return false
  const at = system.findIndex((part: Part) => typeof part?.text === "string" && part.text.includes(END))
  if (at < 0) return false
  const text = system[at].text as string
  const cut = text.indexOf(END) + END.length
  if (createHash("sha256").update(text.slice(0, cut)).digest("hex") !== HOST_ONLY) return false
  system[at] = {...system[at], text: text.slice(cut).trimStart()}
  return true
}
