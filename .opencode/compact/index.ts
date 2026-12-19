import { appendFile, mkdir } from "node:fs/promises"
import path from "node:path"
import { Plugin } from "@opencode/plugin"
import {
  THRESHOLD,
  buildStepMetric,
  contextOf,
  detectStuck,
  maskMessages,
  shouldCompact,
  type ChatMessage,
  type ToolSignature,
} from "./logic.ts"

const safeId = (id: string): string => id.replace(/[^a-zA-Z0-9._-]/g, "_")

const appendJsonl = async (filePath: string, row: unknown): Promise<void> => {
  await mkdir(path.dirname(filePath), { recursive: true })
  await appendFile(filePath, `${JSON.stringify(row)}
`, "utf8")
}

// Quantized observation masking + searchable session records + loop guard +
// JSONL token telemetry + 200k safety-ceiling compaction.
export default Plugin.define({
  id: "stilra-compact",
  async setup(ctx) {
    const root = ctx.location?.directory ?? process.cwd()
    const recordsDir = path.join(root, "target", "agent-records")
    const metricsFile = path.join(root, "target", "agent-metrics", "steps.jsonl")

    const pending = new Set<string>()
    const history = new Map<string, ToolSignature[]>()
    const lastSavedChars = new Map<string, number>()
    const lastStuck = new Map<string, boolean>()

    // 1. Archive full tool outputs on disk so masked turns stay 100% recoverable,
    //    and track recent tool signatures for stuck-loop detection.
    await ctx.tool.hook("execute.after", async (event: any) => {
      const sessionID = String(event.sessionID ?? "unknown")
      const tool = String(event.tool ?? "tool")
      const argsKey = JSON.stringify(event.input ?? event.args ?? "").slice(0, 240)
      const output = typeof event.output === "string"
        ? event.output
        : JSON.stringify(event.output ?? "")
      const failed = Boolean(event.error) || / (error\[E|FAIL\s+|exit code [1-9]|command failed)/i.test(output)

      const list = history.get(sessionID) ?? []
      list.push({ tool, argsKey, failed })
      if (list.length > 12) list.shift()
      history.set(sessionID, list)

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
        console.error(`[stilra-compact] record write failed for ${sessionID}`, error)
      }
    })

    // 2. Mask old bulky tool outputs on outgoing model requests (cache-quantized)
    //    and inject a stop-loss nudge when a stuck loop is detected.
    await ctx.session.hook("context", (event: any) => {
      const sessionID = String(event.sessionID ?? "unknown")
      if (Array.isArray(event.messages)) {
        const stats = maskMessages(event.messages as ChatMessage[], safeId(sessionID))
        lastSavedChars.set(sessionID, stats.savedChars)
      }
      const stuck = detectStuck(history.get(sessionID) ?? [])
      lastStuck.set(sessionID, stuck !== null)
      if (stuck && Array.isArray(event.system)) {
        event.system.push({
          type: "text",
          text: `[loop-guard] Repeated failing call (${stuck.tool}) detected 3x. Stop retrying the same command; inspect root cause or report BLOCKED.`,
        })
      }
    })

    // 3. Log per-step telemetry and enforce the 200k safety compaction ceiling.
    const controller = new AbortController()
    void (async () => {
      for await (const event of ctx.event.subscribe({
        types: ["session.step.ended", "session.compaction.ended"],
        signal: controller.signal,
      })) {
        const { sessionID } = event.data
        if (event.type === "session.compaction.ended") {
          pending.delete(sessionID)
          continue
        }
        const compactNow = shouldCompact(event.data.tokens, pending, sessionID)
        const metric = buildStepMetric(
          sessionID,
          event.data.tokens,
          lastSavedChars.get(sessionID) ?? 0,
          compactNow,
          lastStuck.get(sessionID) ?? false,
        )
        try {
          await appendJsonl(metricsFile, metric)
        } catch (error) {
          console.error(`[stilra-compact] metric write failed for ${sessionID}`, error)
        }
        if (!compactNow) continue
        pending.add(sessionID)
        console.log(
          `[stilra-compact] ${sessionID} context ${contextOf(event.data.tokens)} >= ${THRESHOLD}, compacting`,
        )
        try {
          await ctx.session.compact({ sessionID })
        } catch (error) {
          pending.delete(sessionID)
          console.error(`[stilra-compact] compact failed for ${sessionID}`, error)
        }
      }
    })()

    return () => controller.abort()
  },
})
