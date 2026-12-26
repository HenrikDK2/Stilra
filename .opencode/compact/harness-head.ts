import { existsSync, lstatSync, readFileSync } from "node:fs"
import path from "node:path"

const readPackedRef = (gitDir: string, refPath: string): string | null => {
  const packedPath = path.join(gitDir, "packed-refs")
  if (!existsSync(packedPath)) return null
  const lines = readFileSync(packedPath, "utf8").split(/\r?\n/)
  for (const line of lines) {
    if (!line || line.startsWith("#") || line.startsWith("^")) continue
    const spaceIdx = line.indexOf(" ")
    if (spaceIdx <= 0) continue
    if (line.slice(spaceIdx + 1).trim() === refPath) {
      return line.slice(0, spaceIdx).trim() || null
    }
  }
  return null
}

const HEX_SHA = /^[0-9a-f]{7,64}$/i
const validSha = (value: string | null | undefined): string | null =>
  value && HEX_SHA.test(value) ? value : null

// Reads a repo, worktree, or submodule HEAD SHA directly from disk (no subprocess per turn).
// Supports loose refs, packed-refs, commondir (worktrees), and detached HEAD.
export const readGitHeadQuick = (dir: string): string | null => {
  try {
    const dotGit = path.join(dir, ".git")
    const stat = lstatSync(dotGit)
    let gitDir = dotGit
    if (stat.isFile()) {
      const ptr = readFileSync(dotGit, "utf8").trim()
      if (!ptr.startsWith("gitdir:")) return null
      gitDir = path.resolve(dir, ptr.slice("gitdir:".length).trim())
    }
    const commonDirFile = path.join(gitDir, "commondir")
    const commonDir = existsSync(commonDirFile)
      ? path.resolve(gitDir, readFileSync(commonDirFile, "utf8").trim())
      : gitDir
    const head = readFileSync(path.join(gitDir, "HEAD"), "utf8").trim()
    if (head.startsWith("ref:")) {
      const refPath = head.slice("ref:".length).trim()
      const looseInGitDir = path.join(gitDir, refPath)
      if (existsSync(looseInGitDir)) {
        return validSha(readFileSync(looseInGitDir, "utf8").trim())
      }
      if (commonDir !== gitDir) {
        const looseInCommon = path.join(commonDir, refPath)
        if (existsSync(looseInCommon)) {
          return validSha(readFileSync(looseInCommon, "utf8").trim())
        }
      }
      return validSha(readPackedRef(gitDir, refPath) ?? (commonDir !== gitDir ? readPackedRef(commonDir, refPath) : null))
    }
    return validSha(head)
  } catch {
    return null
  }
}
