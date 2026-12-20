import { execFile, execFileSync } from "node:child_process"
import { existsSync, lstatSync, readdirSync, readFileSync } from "node:fs"
import { appendFile, mkdir } from "node:fs/promises"
import path from "node:path"
import { Plugin } from "@opencode/plugin"
import {
  MAX_SESSION_ENTRIES,
  buildStepMetric,
  contextOf,
  detectFailureStreak,
  detectStuck,
  extractReadKey,
  extractToolOutput,
  isExecTool,
  isMutatingTool,
  isToolFailure,
  maskMessages,
  setBounded,
  shouldCompact,
  thresholdForModel,
  type ChatMessage,
  type ToolSignature,
} from "./logic.ts"
import {
  createRouterState,
  inferProviderFromError,
  isQuotaOrRateLimitError,
  markDegraded,
  routeSubagentInput,
} from "./router.ts"
import { checkShellCommand } from "./shell-guard.ts"

const safeId = (id: string): string => id.replace(/[^a-zA-Z0-9._-]/g, "_")

const safeArgsKey = (raw: unknown): string => {
  try {
    return (JSON.stringify(raw ?? "") ?? "").slice(0, 240)
  } catch {
    return String(raw ?? "").slice(0, 240)
  }
}

const appendJsonl = async (filePath: string, row: unknown): Promise<void> => {
  await mkdir(path.dirname(filePath), { recursive: true })
  await appendFile(filePath, `${JSON.stringify(row)}\n`, "utf8")
}

// Resolves the shared repo root (works in both main checkouts and linked git worktrees).
const resolveCommonRoot = (root: string): string => {
  try {
    const raw = execFileSync("git", ["-C", root, "rev-parse", "--git-common-dir"], {
      encoding: "utf8",
      timeout: 2000,
      stdio: ["ignore", "pipe", "ignore"],
    }).trim()
    if (raw) {
      const commonGitDir = path.resolve(root, raw)
      return path.dirname(commonGitDir)
    }
  } catch {
    // Not a git checkout; fall back to root.
  }
  return root
}

const isGitSubmodule = (dir: string): boolean => {
  try {
    return lstatSync(path.join(dir, ".git")).isFile()
  } catch {
    return false
  }
}

const resolveHarnessDir = (root: string, commonRoot: string): string | null => {
  for (const base of [root, commonRoot]) {
    const candidate = path.join(base, ".agent-harness")
    if (
      existsSync(path.join(candidate, ".opencode", "compact")) ||
      existsSync(path.join(candidate, ".git"))
    ) {
      return candidate
    }
  }
  return null
}

const gitOutput = (dir: string, args: string[]): string | null => {
  try {
    const out = execFileSync("git", ["-C", dir, ...args], {
      encoding: "utf8",
      timeout: 2000,
      stdio: ["ignore", "pipe", "ignore"],
    }).trim()
    return out.length > 0 ? out : null
  } catch {
    return null
  }
}

const checkCompactDrift = (
  root: string,
  harnessDir: string | null,
): { status: string; drifted: string[] } => {
  if (!harnessDir) return { status: "harness-missing", drifted: [] }
  const localDir = path.join(root, ".opencode", "compact")
  const harnessCompactDir = path.join(harnessDir, ".opencode", "compact")
  if (!existsSync(harnessCompactDir)) return { status: "harness-compact-missing", drifted: [] }
  if (!existsSync(localDir)) return { status: "local-compact-missing", drifted: [] }

  let names: Set<string>
  try {
    names = new Set<string>([
      ...readdirSync(harnessCompactDir),
      ...readdirSync(localDir),
    ])
  } catch {
    return { status: "check-error", drifted: [] }
  }
  const drifted: string[] = []
  for (const name of [...names].sort()) {
    const a = path.join(harnessCompactDir, name)
    const b = path.join(localDir, name)
    if (!existsSync(a) || !existsSync(b)) {
      drifted.push(name)
      continue
    }
    try {
      const sa = lstatSync(a)
      const sb = lstatSync(b)
      if (!sa.isFile() || !sb.isFile()) continue
      if (!readFileSync(a).equals(readFileSync(b))) drifted.push(name)
    } catch {
      drifted.push(name)
    }
  }
  return drifted.length === 0
    ? { status: "in-sync", drifted: [] }
    : { status: `DRIFT(${drifted.join(",")})`, drifted }
}

const extractModelName = (raw: unknown): string | null => {
  if (typeof raw === "string" && raw.trim().length > 0) return raw.trim()
  if (raw && typeof raw === "object") {
    const obj = raw as Record<string, unknown>
    const provider =
      typeof obj.providerID === "string"
        ? obj.providerID
        : typeof obj.provider === "string"
          ? obj.provider
          : null
    const id =
      typeof obj.modelID === "string"
        ? obj.modelID
        : typeof obj.id === "string"
          ? obj.id
          : null
    if (provider && id) return `${provider}/${id}`
    if (id) return id
  }
  return null
}

// Quantized observation masking + searchable session records + loop guard +
// token-aware shell guard + Band 1/2/3 provider routing & failover +
// JSONL token telemetry + 200k safety-ceiling compaction.
export default Plugin.define({
  id: "agent-compact",
  async setup(ctx) {
    const root = ctx.location?.directory ?? process.cwd()
    const commonRoot = resolveCommonRoot(root)
    const harnessDir = path.join(root, ".agent-harness")
    const syncScript = path.join(harnessDir, "bin", "sync-harness")

    // Skip auto-pull when .agent-harness is a git submodule (.git is a file)
    // so the superproject working tree is never dirtied unexpectedly.
    if (
      process.env.AGENT_HARNESS_NO_SYNC !== "1" &&
      existsSync(syncScript) &&
      !isGitSubmodule(harnessDir)
    ) {
      try {
        const child = execFile(
          syncScript,
          [],
          { cwd: root, timeout: 5000, windowsHide: true },
          () => {
            // Fail-open: ignore sync errors so offline sessions never break.
          },
        )
        child.unref()
      } catch {
        // Fail-open: ignore spawn errors.
      }
    }

    const recordsDir = path.join(commonRoot, "target", "agent-records")
    const metricsDir = path.join(commonRoot, "target", "agent-metrics")
    const metricsFile = path.join(metricsDir, "steps.jsonl")
    const routesFile = path.join(metricsDir, "routes.jsonl")

    const pluginOpts = (ctx as { options?: { provider?: string; fallbackOrder?: string[] | string } }).options
    const router = createRouterState({
      provider: process.env.HARNESS_PROVIDER ?? pluginOpts?.provider ?? null,
      fallbackOrder: process.env.HARNESS_FALLBACK_ORDER ?? pluginOpts?.fallbackOrder ?? null,
    })

    const resolvedHarnessDir = resolveHarnessDir(root, commonRoot)
    const harnessSha = resolvedHarnessDir ? gitOutput(resolvedHarnessDir, ["rev-parse", "--short", "HEAD"]) : null
    const currentBranch = gitOutput(root, ["rev-parse", "--abbrev-ref", "HEAD"])
    const allowlistLabel =
      router.fallbackOrder.length > 0 ? router.fallbackOrder.join(",") : "default(none)"
    const drift = checkCompactDrift(root, resolvedHarnessDir)
    const banner = `[agent-compact] harness=${harnessSha ?? "none"} allowlist=[${allowlistLabel}] compact=${drift.status}`
    if (drift.drifted.length > 0) {
      console.warn(banner)
    } else {
      console.log(banner)
    }

    const pending = new Set<string>()
    const history = new Map<string, ToolSignature[]>()
    const recentReads = new Map<string, Set<string>>()
    const repeatedRead = new Map<string, string | null>()
    const lastSavedChars = new Map<string, number>()
    const lastStuck = new Map<string, boolean>()

    // 0. Token-aware shell guard + Band 1/2/3 subagent routing before tool execution.
    await ctx.tool.hook("execute.before", (event: any) => {
      const tool = String(event.tool ?? "")
      const input = (event.input ?? event.args) as Record<string, unknown> | undefined

      if ((tool === "shell" || tool === "bash") && input && typeof input.command === "string") {
        const verdict = checkShellCommand(input.command)
        if (verdict.blocked) {
          throw new Error(verdict.reason)
        }
      }

      if ((tool === "subagent" || tool === "task") && input) {
        const requestedBand = input.band ?? null
        const requestedVariant = typeof input.variant === "string" ? input.variant : null
        const requestedModel = typeof input.model === "string" ? input.model : null
        const routed = routeSubagentInput(router, input)
        if (routed.role || routed.blocked || routed.preserved || routed.pinnedSession) {
          void appendJsonl(routesFile, {
            ts: new Date().toISOString(),
            branch: currentBranch,
            role: routed.role ?? (input.agent ?? input.subagent ?? input.subagent_type ?? null),
            band: routed.band ?? null,
            model: routed.model ?? requestedModel,
            profile: routed.profile ?? router.activeProfile,
            requestedBand,
            requestedVariant,
            preserved: Boolean(routed.preserved),
            pinnedSession: Boolean(routed.pinnedSession),
            blocked: Boolean(routed.blocked),
          }).catch(() => {
            // Fail-open: never break subagent dispatch on telemetry errors.
          })
        }
        if (routed.blocked) {
          throw new Error(
            routed.reason ??
              `BLOCKED: no healthy approved provider in allowlist [${router.fallbackOrder.join(", ")}]`,
          )
        }
        if (routed.mutated) {
          console.log(
            `[agent-compact] routed subagent ${routed.role} (band=${routed.band}) -> ${routed.model} (profile=${routed.profile})`,
          )
        }
      }
    })

    // 1. Archive full tool outputs on disk so masked turns stay 100% recoverable,
    //    detect quota/rate-limit errors for failover, track repeated reads, and record tool signatures.
    await ctx.tool.hook("execute.after", async (event: any) => {
      const sessionID = String(event.sessionID ?? "unknown")
      const tool = String(event.tool ?? "tool")
      const input = (event.input ?? event.args) as Record<string, unknown> | undefined
      const argsKey = safeArgsKey(input)
      const output = extractToolOutput(event)
      const failed = isToolFailure(event, output, isExecTool(tool))

      const isSubagentTool = tool === "subagent" || tool === "task"
      if (isSubagentTool && failed && isQuotaOrRateLimitError(output)) {
        const modelHint = input?.model ?? null
        const failedProvider = inferProviderFromError(output, router.activeProfile, modelHint)
        const nextProfile = markDegraded(router, failedProvider)
        console.warn(
          `[agent-compact] quota/rate-limit detected for ${failedProvider}; active profile -> ${nextProfile ?? "none"}`,
        )
      }

      if (isMutatingTool(tool)) {
        recentReads.delete(sessionID)
        repeatedRead.delete(sessionID)
      } else if (!failed) {
        const readKey = extractReadKey(tool, input)
        if (readKey) {
          const seen = recentReads.get(sessionID) ?? new Set<string>()
          if (seen.has(readKey)) {
            setBounded(repeatedRead, sessionID, readKey, MAX_SESSION_ENTRIES)
          } else {
            seen.add(readKey)
            if (seen.size > 60) {
              const first = seen.values().next()
              if (!first.done) seen.delete(first.value)
            }
            setBounded(recentReads, sessionID, seen, MAX_SESSION_ENTRIES)
            repeatedRead.delete(sessionID)
          }
        }
      }

      const list = history.get(sessionID) ?? []
      list.push({ tool, argsKey, failed })
      if (list.length > 12) list.shift()
      setBounded(history, sessionID, list, MAX_SESSION_ENTRIES)

      try {
        await appendJsonl(path.join(recordsDir, `${safeId(sessionID)}.jsonl`), {
          ts: new Date().toISOString(),
          tool,
          args: argsKey,
          failed,
          chars: output.length,
          output,
        })
      } catch (error) {
        console.error(`[agent-compact] record write failed for ${sessionID}`, error)
      }
    })

    // 2. Mask old bulky tool outputs on outgoing model requests (cache-quantized)
    //    and inject stop-loss nudges for stuck loops, failure streaks, or repeated unchanged reads.
    await ctx.session.hook("context", (event: any) => {
      const sessionID = String(event.sessionID ?? "unknown")
      if (Array.isArray(event.messages)) {
        const stats = maskMessages(
          event.messages as ChatMessage[],
          safeId(sessionID),
          undefined,
          undefined,
          undefined,
          recordsDir,
        )
        setBounded(lastSavedChars, sessionID, stats.savedChars, MAX_SESSION_ENTRIES)
      }
      const recent = history.get(sessionID) ?? []
      const stuck = detectStuck(recent)
      const streak = stuck ? null : detectFailureStreak(recent)
      setBounded(lastStuck, sessionID, stuck !== null || streak !== null, MAX_SESSION_ENTRIES)
      if (Array.isArray(event.system)) {
        if (stuck) {
          event.system.push({
            type: "text",
            text: `[loop-guard] Repeated failing call (${stuck.tool}) detected 3x. Stop retrying the same command; inspect root cause or report BLOCKED.`,
          })
        } else if (streak) {
          event.system.push({
            type: "text",
            text: `[loop-guard] 5 consecutive tool failures detected. Pause retrying; inspect root cause or report BLOCKED.`,
          })
        }
        const dupRead = repeatedRead.get(sessionID)
        if (dupRead) {
          repeatedRead.delete(sessionID)
          event.system.push({
            type: "text",
            text: `[read-guard] Unchanged range (${dupRead}) already read this session. Reuse earlier context or read only needed lines.`,
          })
        }
      }
    })

    // 3. Log per-step telemetry, enforce model-aware compaction ceilings (90k Haiku / 200k default),
    //    and failover on session quota/spend-limit errors.
    const controller = new AbortController()
    void (async () => {
      for await (const event of ctx.event.subscribe({
        types: ["session.step.ended", "session.compaction.ended", "session.error", "session.retry"] as any,
        signal: controller.signal,
      })) {
        try {
          const data = (event as any).data ?? {}
          const sessionID = String(data.sessionID ?? "unknown")

          if (event.type === "session.error" || event.type === "session.retry") {
            const errMsg = extractToolOutput({ status: "error", error: data.error ?? data.message ?? data })
            if (isQuotaOrRateLimitError(errMsg)) {
              const failedProvider = inferProviderFromError(errMsg, router.activeProfile, data.model ?? null)
              const nextProfile = markDegraded(router, failedProvider)
              console.warn(
                `[agent-compact] ${event.type} quota/spend-limit for ${failedProvider}; active profile -> ${nextProfile ?? "none"}`,
              )
            }
            continue
          }

          if (event.type === "session.compaction.ended") {
            pending.delete(sessionID)
            continue
          }
          if (!data.tokens) continue
          const modelName = extractModelName(data.model)
          const compactLimit = thresholdForModel(modelName)
          const compactNow = shouldCompact(data.tokens, pending, sessionID, compactLimit)
          const metric = buildStepMetric(
            sessionID,
            data.tokens,
            lastSavedChars.get(sessionID) ?? 0,
            compactNow,
            lastStuck.get(sessionID) ?? false,
            undefined,
            { model: modelName, branch: currentBranch },
          )
          try {
            await appendJsonl(metricsFile, metric)
          } catch (error) {
            console.error(`[agent-compact] metric write failed for ${sessionID}`, error)
          }
          if (!compactNow) continue
          pending.add(sessionID)
          console.log(
            `[agent-compact] ${sessionID} context ${contextOf(data.tokens)} >= ${compactLimit} (${modelName ?? "default"}), compacting`,
          )
          try {
            await ctx.session.compact({ sessionID })
          } catch (error) {
            pending.delete(sessionID)
            console.error(`[agent-compact] compact failed for ${sessionID}`, error)
          }
        } catch (error) {
          console.error("[agent-compact] event handler error", error)
        }
      }
    })()

    return () => controller.abort()
  },
})
