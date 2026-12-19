import assert from "node:assert/strict"
import { test } from "node:test"
import {
  KEEP_RECENT_TOOLS,
  MASK_MIN_CHARS,
  MASK_QUANTUM,
  THRESHOLD,
  buildStepMetric,
  contextOf,
  detectStuck,
  maskMessages,
  maskWatermark,
  shouldCompact,
  type ChatMessage,
} from "./logic.ts"

const t = (input: number, read = 0, write = 0) => ({ input, cache: { read, write } })

test("sums input and both cache counters", () => assert.equal(contextOf(t(1, 2, 3)), 6))
test("below threshold does not compact", () =>
  assert.equal(shouldCompact(t(THRESHOLD - 1), new Set(), "a"), false))
test("at threshold compacts", () =>
  assert.equal(shouldCompact(t(0, THRESHOLD - 5, 5), new Set(), "a"), true))
test("pending session is skipped, others are not", () => {
  const pending = new Set(["a"])
  assert.equal(shouldCompact(t(THRESHOLD), pending, "a"), false)
  assert.equal(shouldCompact(t(THRESHOLD), pending, "b"), true)
})

test("watermark quantizes masking to preserve prompt-cache prefix", () => {
  assert.equal(maskWatermark(KEEP_RECENT_TOOLS + MASK_QUANTUM - 1), 0)
  assert.equal(maskWatermark(KEEP_RECENT_TOOLS + MASK_QUANTUM), MASK_QUANTUM)
  assert.equal(maskWatermark(KEEP_RECENT_TOOLS + MASK_QUANTUM + 4), MASK_QUANTUM)
  assert.equal(maskWatermark(KEEP_RECENT_TOOLS + MASK_QUANTUM * 2), MASK_QUANTUM * 2)
})

test("masks only old bulky tool outputs and preserves recent or short outputs", () => {
  const big = "x".repeat(MASK_MIN_CHARS + 50)
  const small = "ok"
  const total = KEEP_RECENT_TOOLS + MASK_QUANTUM
  const msgs: ChatMessage[] = Array.from({ length: total }, (_, i) => ({
    role: "tool",
    parts: [{ type: "tool-result", tool: "shell", output: i === 1 ? small : big }],
  }))
  const stats = maskMessages(msgs, "sess1")
  assert.equal(stats.watermark, MASK_QUANTUM)
  assert.equal(stats.maskedCount, MASK_QUANTUM - 1)
  assert.ok(stats.savedChars > 0)
  assert.match(msgs[0].parts![0].output!, /^\[masked tool #0 \(shell, /)
  assert.equal(msgs[1].parts![0].output, small)
  assert.equal(msgs[MASK_QUANTUM].parts![0].output, big)
})

test("detects three consecutive identical failing tool calls", () => {
  const sig = { tool: "shell", argsKey: "bin/run cargo test", failed: true }
  assert.equal(detectStuck([sig, sig]), null)
  assert.deepEqual(detectStuck([sig, sig, sig]), sig)
  assert.equal(detectStuck([sig, { ...sig, failed: false }, sig]), null)
})

test("builds structured step metric", () => {
  const m = buildStepMetric("s1", { input: 10, output: 5, cache: { read: 20, write: 3 } }, 900, false, false, "2026-12-18T00:00:00Z")
  assert.equal(m.context, 33)
  assert.equal(m.maskedChars, 900)
  assert.equal(m.output, 5)
})
