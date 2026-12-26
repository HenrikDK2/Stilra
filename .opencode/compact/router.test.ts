import assert from "node:assert/strict"
import { test } from "node:test"
import {
  BANDS,
  ROLE_DEFAULT_BAND,
  ROLE_NAMES,
  createRouterState,
  createSessionRouterRegistry,
  formatModelSpec,
  inferProfileFromModel,
  inferProviderFromError,
  isQuotaOrRateLimitError,
  markDegraded,
  nextHealthyProfile,
  resolveBandModel,
  routeSubagentInput,
  setDetectedProfile,
  type Band,
  type ProfileName,
  type RoleName,
} from "./router.ts"

const model = (profile: ProfileName, band: Band) => formatModelSpec(BANDS[profile][band - 1])
const normal = (role: RoleName, profile: ProfileName) => model(profile, ROLE_DEFAULT_BAND[role])

test("every profile has six bands, and the top two are no role's default", () => {
  assert.deepEqual(Object.keys(BANDS).sort(), [
    "anthropic", "claude-agent", "google", "google-ai-plan", "google-hybrid", "openai",
  ])
  for (const profile of Object.keys(BANDS) as ProfileName[]) {
    const names = BANDS[profile].map(formatModelSpec)
    assert.equal(names.length, 6, profile)
    // The Google plan has nothing above band 5.
    assert.equal(new Set(names).size, profile === "google-ai-plan" ? 5 : 6, `${profile} repeats a band`)
    for (const spec of BANDS[profile]) assert.ok(spec.providerID && spec.id && spec.variant, profile)
  }
  for (const role of ROLE_NAMES) assert.ok(ROLE_DEFAULT_BAND[role] < 5, role)
})

test("the same band is the same model for every role", () => {
  const state = createRouterState({ provider: "claude-agent" })
  for (const agent of ["worker", "reviewer", "runner", "scout"]) {
    for (const band of [1, 2, 3, 4] as const) {
      const input: Record<string, unknown> = { agent, band, prompt: "x" }
      const routed = routeSubagentInput(state, input)
      assert.equal(routed.band, band)
      assert.equal(input.model, model("claude-agent", band))
    }
  }
  const effort: Record<string, unknown> = { agent: "worker", band: 4, variant: "xhigh", prompt: "audit" }
  routeSubagentInput(state, effort)
  assert.equal(effort.model, `${model("claude-agent", 4).split("#")[0]}#xhigh`)
  assert.equal(formatModelSpec(resolveBandModel(state, 3, "low")!), `${model("claude-agent", 3).split("#")[0]}#low`)
})

test("the lead may start at band 5; band 6 needs a failure at band 5", () => {
  const state = createRouterState({ provider: "claude-agent" })
  for (const brief of [{ band: 5, prompt: "hard" }, { prompt: "band: 5\nhard" }, { prompt: "band: 5 (lock-free queue)\nhard" }]) {
    assert.equal(routeSubagentInput(state, { agent: "worker", ...brief }).model, "claude-agent/sonnet#xhigh")
  }
  for (const brief of [
    { band: 6, prompt: "hard" },
    { prompt: "band: 6\nhard" },
    { prompt: "band: 6 (failed-4)\nhard" },
    { prompt: "band: 6 (not failed-5)\nhard" },
    { prompt: "band: 6 (never failed-5)\nhard" },
    { prompt: "band: 6 (no failed-5)\nhard" },
    { prompt: "band: 6 (non-failed-5)\nhard" },
    { prompt: "band: 6 (untested, not failed-5)\nhard" },
    { prompt: "band: 6 (failed-50)\nhard" },
  ]) {
    const input: Record<string, unknown> = { agent: "worker", ...brief }
    const routed = routeSubagentInput(state, input)
    assert.equal(routed.blocked, true, JSON.stringify(brief))
    assert.match(routed.reason ?? "", /band: 6 \(failed-5\)/)
    assert.equal(input.model, undefined)
  }
  for (const brief of [{ band: "6 (failed-5)", prompt: "hard" }, { prompt: "band: 6 (failed-5)\r\nhard" },
    { prompt: "band: 6 (crafted-input, failed-5)\nhard" }]) {
    assert.equal(routeSubagentInput(state, { agent: "worker", ...brief }).model, model("claude-agent", 6))
  }
})

test("the brief's first line sets the band; the field wins; anything else there is refused", () => {
  const state = createRouterState({ provider: "openai" })
  const cases = [
    { prompt: "band: 2\nSplit files.", expected: model("openai", 2) },
    { prompt: "band: 2\nSplit files.", band: " 1 ", expected: model("openai", 1) },
    { prompt: "band: 4 (security)\r\nReview.", expected: model("openai", 4) },
    { prompt: "band: 4 (concurrency, unknown cause)\nFix.", expected: model("openai", 4) },
    { prompt: "Example:\nband: 2", expected: normal("worker", "openai") },
  ]
  for (const { expected, ...brief } of cases) {
    assert.equal(routeSubagentInput(state, { agent: "worker", ...brief }).model, expected, JSON.stringify(brief))
  }
  for (const band of ["", 0, 7, 1.5, "high", "2-lite", true]) {
    const input: Record<string, unknown> = { agent: "reviewer", band, prompt: "docs" }
    const routed = routeSubagentInput(state, input)
    assert.equal(routed.blocked, true, String(band))
    assert.equal(routed.role, "reviewer")
    assert.match(routed.reason ?? "", /invalid band/)
    assert.equal(input.model, undefined)
  }
  for (const prompt of ["band: 2-lite\nSplit files.", "band: 2 then split the files", "band:"]) {
    assert.match(routeSubagentInput(state, { agent: "worker", prompt }).reason ?? "", /invalid band/, prompt)
  }
  assert.equal(routeSubagentInput(state, { agent: "worker", prompt: "band: 9", sessionID: "existing" }).pinnedSession, true)
})

test("preserves default behavior when no provider is configured and healthy", () => {
  const state = createRouterState()
  assert.equal(state.activeProfile, null)
  assert.deepEqual(state.fallbackOrder, [])
  assert.equal(resolveBandModel(state, 1), null)
  const input: Record<string, unknown> = { agent: "runner", prompt: "test" }
  const res = routeSubagentInput(state, input)
  assert.equal(res.mutated, false)
  assert.equal(res.blocked, undefined)
  assert.equal(input.model, undefined)
})

test("hard allowlist never auto-appends unapproved profiles", () => {
  const onlyGooglePlan = createRouterState({ provider: "google-ai-plan" })
  assert.deepEqual(onlyGooglePlan.fallbackOrder, ["google-ai-plan"])

  const explicitList = createRouterState({
    provider: "claude-agent",
    fallbackOrder: "google-ai-plan, claude-agent, bogus-provider",
  })
  assert.deepEqual(explicitList.fallbackOrder, ["claude-agent", "google-ai-plan"])

  const fallbackOnly = createRouterState({ fallbackOrder: ["google-ai-plan"] })
  assert.equal(fallbackOnly.configuredProfile, null)
  assert.deepEqual(fallbackOnly.fallbackOrder, ["google-ai-plan"])
})

test("blocks subagent routing when all approved profiles are degraded", () => {
  const now = 500_000
  const state = createRouterState({
    provider: "claude-agent",
    fallbackOrder: ["claude-agent", "google-ai-plan"],
    cooldownMs: 60_000,
  })
  markDegraded(state, "claude-agent", now)
  assert.equal(state.activeProfile, "google-ai-plan")

  const next = markDegraded(state, "google-ai-plan", now + 10)
  assert.equal(next, null)
  assert.equal(state.activeProfile, null)
  assert.equal(nextHealthyProfile(state, now + 20), null)
  assert.equal(resolveBandModel(state, 3, undefined, now + 20), null)

  const input: Record<string, unknown> = { agent: "worker", prompt: "fix bug" }
  const routed = routeSubagentInput(state, input, now + 20)
  assert.equal(routed.mutated, false)
  assert.equal(routed.blocked, true)
  assert.match(routed.reason ?? "", /BLOCKED: no healthy approved provider in allowlist \[claude-agent, google-ai-plan\]/)
  assert.equal(input.model, undefined)

  // After cooldown expires, preferred profile recovers cleanly
  const recovered = routeSubagentInput(state, input, now + 60_011)
  assert.equal(recovered.mutated, true)
  assert.equal(recovered.profile, "claude-agent")
  assert.equal(state.activeProfile, "claude-agent")
  assert.equal(input.model, normal("worker", "claude-agent"))
})

test("preserves explicit input.model without overwriting", () => {
  const state = createRouterState({ provider: "google-ai-plan" })
  const input: Record<string, unknown> = {
    agent: "worker",
    model: "claude-agent/opus#high",
    prompt: "do work",
  }
  const res = routeSubagentInput(state, input)
  assert.equal(res.mutated, false)
  assert.equal(res.preserved, true)
  assert.equal(res.role, "worker")
  assert.equal(input.model, "claude-agent/opus#high")
})

test("never mutates model for an existing sessionID (pins worker mid-patch)", () => {
  const state = createRouterState({ provider: "google-ai-plan" })
  const input: Record<string, unknown> = {
    agent: "worker",
    sessionID: "ses_abc123",
    prompt: "continue patch",
  }
  const res = routeSubagentInput(state, input)
  assert.equal(res.mutated, false)
  assert.equal(res.pinnedSession, true)
  assert.equal(res.role, "worker")
  assert.equal(input.model, undefined)
})

test("preferred profile recovers after cooldown instead of staying stuck on lower-priority fallback", () => {
  const now = 2_000_000
  const state = createRouterState({
    provider: "claude-agent",
    fallbackOrder: ["claude-agent", "google-ai-plan"],
    cooldownMs: 30_000,
  })

  markDegraded(state, "claude-agent", now)
  assert.equal(state.activeProfile, "google-ai-plan")
  assert.equal(formatModelSpec(resolveBandModel(state, 3, undefined, now + 1000)!), model("google-ai-plan", 3))

  // Cooldown expires: the next call must recover to claude-agent
  const spec = resolveBandModel(state, 3, undefined, now + 30_001)
  assert.ok(spec)
  assert.equal(formatModelSpec(spec), model("claude-agent", 3))
  assert.equal(state.activeProfile, "claude-agent")
})

test("failover marks provider degraded and advances to next healthy profile with Band routing", () => {
  const now = 1_000_000
  const state = createRouterState({
    provider: "claude-agent",
    fallbackOrder: ["claude-agent", "google-ai-plan", "google", "openai"],
    cooldownMs: 60_000,
  })

  const next = markDegraded(state, "claude-agent", now)
  assert.equal(next, "google-ai-plan")
  assert.equal(state.activeProfile, "google-ai-plan")

  const runnerInput: Record<string, unknown> = { agent: "runner", prompt: "run gate" }
  const routed = routeSubagentInput(state, runnerInput, now + 1000)
  assert.equal(routed.mutated, true)
  assert.equal(runnerInput.model, normal("runner", "google-ai-plan"))

  // Degrading google-ai-plan also skips google-hybrid (which depends on google-ai-plan) and lands on google
  const state2 = createRouterState({
    provider: "google-ai-plan",
    fallbackOrder: ["google-ai-plan", "google-hybrid", "google"],
    cooldownMs: 60_000,
  })
  const next2 = markDegraded(state2, "google-ai-plan", now)
  assert.equal(next2, "google")
  assert.equal(formatModelSpec(resolveBandModel(state2, 3, undefined, now + 1)!), model("google", 3))

  // After cooldown expires, degraded provider recovers
  assert.equal(formatModelSpec(resolveBandModel(state, 4, undefined, now + 60_001)!), model("claude-agent", 4))
})

test("detects quota, spend-limit, and 429 rate-limit errors", () => {
  assert.equal(isQuotaOrRateLimitError("HTTP 429 Too Many Requests"), true)
  assert.equal(isQuotaOrRateLimitError("status: 429"), true)
  assert.equal(isQuotaOrRateLimitError("429 rate limit reached"), true)
  assert.equal(isQuotaOrRateLimitError("You have reached your spend limit for this month"), true)
  assert.equal(isQuotaOrRateLimitError("RESOURCE_EXHAUSTED: quota exceeded"), true)
  assert.equal(isQuotaOrRateLimitError("rate_limit_error: retry after 30s"), true)
  assert.equal(isQuotaOrRateLimitError("error at src/foo.rs:429"), false)
  assert.equal(isQuotaOrRateLimitError("line 429 error"), false)
  assert.equal(isQuotaOrRateLimitError("at line 429 error: bad token"), false)
  assert.equal(isQuotaOrRateLimitError("src/foo.ts:429 error"), false)
  assert.equal(isQuotaOrRateLimitError("HTTP/1.1 429 Error"), true)
  assert.equal(isQuotaOrRateLimitError("429 error: too many requests"), true)
  assert.equal(isQuotaOrRateLimitError("429 tests failed"), false)
  assert.equal(isQuotaOrRateLimitError("error[E0308]: mismatched types"), false)
  assert.equal(isQuotaOrRateLimitError("command failed with exit code 1"), false)
  assert.equal(isQuotaOrRateLimitError("AssertionError: test_rate_limit_backoff failed"), false)
  assert.equal(isQuotaOrRateLimitError("Error: quota_exceeded flag was false"), false)
  assert.equal(isQuotaOrRateLimitError("test: handles 429 error gracefully"), false)
  assert.equal(isQuotaOrRateLimitError("FAIL src/quota.test.ts: handles too many requests"), false)
  assert.equal(isQuotaOrRateLimitError("HTTP 429 Too Many Requests: upstream failed handling 429 retry"), true)
  assert.equal(isQuotaOrRateLimitError("Error: rate limit exceeded while handling rate limit"), true)
  assert.equal(isQuotaOrRateLimitError("API call failed: 429 Too Many Requests while handling too many requests"), true)
  assert.equal(isQuotaOrRateLimitError("FAIL src/client.ts: HTTP 429 Too Many Requests"), true)
})

test("infers provider from error or model hint (string, object, or non-string)", () => {
  assert.equal(inferProviderFromError("429", null, "google-ai-plan/gemini-4-neon"), "google-ai-plan")
  assert.equal(inferProviderFromError("429", null, " google-ai-plan /gemini-4-neon"), "google-ai-plan")
  assert.equal(inferProviderFromError("429", "openai", " /gemini-4-neon"), "openai")
  assert.equal(
    inferProviderFromError("429", null, { providerID: "google", modelID: "gemini-helium" }),
    "google",
  )
  assert.equal(
    inferProviderFromError("429", null, { providerID: " google ", modelID: "gemini-helium" }),
    "google",
  )
  assert.equal(
    inferProviderFromError("429", null, { modelID: "openai/gpt-6.2-sol" }),
    "openai",
  )
  assert.equal(
    inferProviderFromError("429", null, { provider: "openai", id: "gpt-6.2-sol" }),
    "openai",
  )
  assert.equal(
    inferProviderFromError("429", null, { provider: "   ", id: " openai /gpt-6.2-sol" }),
    "openai",
  )
  assert.equal(inferProviderFromError("429", "anthropic", 12345), "anthropic")
  assert.equal(inferProviderFromError("429", "claude-agent", {}), "claude-agent")
  assert.equal(inferProviderFromError("Anthropic spend limit reached", "claude-agent"), "claude-agent")
  assert.equal(inferProviderFromError("Gemini quota exceeded", "google"), "google")
  assert.equal(inferProviderFromError("OpenAI rate limit", null), "openai")
})

test("inferProfileFromModel extracts known profiles from string and object hints", () => {
  assert.equal(inferProfileFromModel("openai/gpt-6.3-astra#medium"), "openai")
  assert.equal(inferProfileFromModel("claude-agent/opus"), "claude-agent")
  assert.equal(inferProfileFromModel("google-ai-plan/gemini-4-neon#high"), "google-ai-plan")
  assert.equal(inferProfileFromModel({ providerID: "openai", modelID: "gpt-6.2-sol" }), "openai")
  assert.equal(inferProfileFromModel({ provider: "anthropic", id: "claude-sonnet-5-6" }), "anthropic")
  assert.equal(inferProfileFromModel({ modelID: "google/gemini-helium" }), "google")
  assert.equal(inferProfileFromModel("unknown-vendor/model"), null)
  assert.equal(inferProfileFromModel(null), null)
})

test("setDetectedProfile binds strict own-provider allowlist without overriding explicit config", () => {
  const auto = createRouterState()
  assert.equal(setDetectedProfile(auto, "openai"), true)
  assert.equal(auto.activeProfile, "openai")
  assert.deepEqual(auto.fallbackOrder, ["openai"])

  const workerInput: Record<string, unknown> = { agent: "worker", prompt: "implement" }
  const res = routeSubagentInput(auto, workerInput)
  assert.equal(res.mutated, true)
  assert.equal(res.profile, "openai")
  assert.equal(workerInput.model, normal("worker", "openai"))

  // Second detection does not overwrite once allowlist is bound
  assert.equal(setDetectedProfile(auto, "claude-agent"), false)
  assert.deepEqual(auto.fallbackOrder, ["openai"])

  // Degrading the auto-detected provider blocks instead of falling back to claude-agent
  markDegraded(auto, "openai", 1000)
  const blockedInput: Record<string, unknown> = { agent: "scout", prompt: "search" }
  const blocked = routeSubagentInput(auto, blockedInput, 1001)
  assert.equal(blocked.blocked, true)
  assert.match(blocked.reason ?? "", /allowlist \[openai\]/)
  assert.equal(blockedInput.model, undefined)

  // Explicit HARNESS_PROVIDER or HARNESS_FALLBACK_ORDER always wins over auto-detection
  const explicit = createRouterState({ provider: "anthropic" })
  assert.equal(setDetectedProfile(explicit, "openai"), false)
  assert.equal(explicit.activeProfile, "anthropic")
  assert.deepEqual(explicit.fallbackOrder, ["anthropic"])
})

test("createSessionRouterRegistry isolates auto-detected providers and degradation across sessions", () => {
  const reg = createSessionRouterRegistry()
  assert.equal(reg.hasExplicitConfig, false)

  // Session A binds OpenAI; Session B binds claude-agent independently
  assert.equal(reg.bindSessionModel("ses_A", "openai/gpt-6.3-astra#medium"), "openai")
  assert.equal(reg.bindSessionModel("ses_B", "claude-agent/opus#medium"), "claude-agent")

  const subA: Record<string, unknown> = { agent: "worker", prompt: "a" }
  const subB: Record<string, unknown> = { agent: "worker", prompt: "b" }
  routeSubagentInput(reg.forSession("ses_A"), subA)
  routeSubagentInput(reg.forSession("ses_B"), subB)
  assert.equal(subA.model, normal("worker", "openai"))
  assert.equal(subB.model, normal("worker", "claude-agent"))

  // Degrading Session A does not affect Session B
  markDegraded(reg.forSession("ses_A"), "openai", 1000)
  const blockedA = routeSubagentInput(reg.forSession("ses_A"), { agent: "scout", prompt: "x" }, 1001)
  const okB: Record<string, unknown> = { agent: "scout", prompt: "y" }
  const resB = routeSubagentInput(reg.forSession("ses_B"), okB, 1001)
  assert.equal(blockedA.blocked, true)
  assert.equal(resB.mutated, true)
  assert.equal(okB.model, normal("scout", "claude-agent"))

  // Missing / empty / "unknown" sessionID never binds or leaks into later sessions
  assert.equal(reg.bindSessionModel(undefined, "openai/gpt-6.3-astra"), null)
  assert.equal(reg.bindSessionModel("", "openai/gpt-6.3-astra"), null)
  assert.equal(reg.bindSessionModel("unknown", "openai/gpt-6.3-astra"), null)
  const freshC: Record<string, unknown> = { agent: "worker", prompt: "c" }
  assert.equal(routeSubagentInput(reg.forSession("unknown"), freshC).mutated, false)
  assert.equal(freshC.model, undefined)

  // Explicit config is shared across sessions and ignores auto-detection
  const explicitReg = createSessionRouterRegistry({ provider: "google-ai-plan" })
  assert.equal(explicitReg.hasExplicitConfig, true)
  assert.equal(explicitReg.bindSessionModel("ses_X", "openai/gpt-6.3-astra"), null)
  const subX: Record<string, unknown> = { agent: "runner", prompt: "x" }
  routeSubagentInput(explicitReg.forSession("ses_X"), subX)
  assert.equal(subX.model, normal("runner", "google-ai-plan"))
})

test("overrides same-provider explicit model drift while preserving cross-provider and band/variant escalations", () => {
  const state = createRouterState({ provider: "openai" })

  // runner/scout bumped to sol -> forced back to luna
  const runner: Record<string, unknown> = { agent: "runner", model: "openai/gpt-6.2-sol#high", prompt: "gate" }
  const rRun = routeSubagentInput(state, runner)
  assert.equal(rRun.mutated, true)
  assert.equal(rRun.overriddenFrom, "openai/gpt-6.2-sol#high")
  assert.equal(runner.model, normal("runner", "openai"))

  const scout: Record<string, unknown> = { agent: "scout", model: "openai/gpt-6.2-sol#high", prompt: "lookup" }
  const rScout = routeSubagentInput(state, scout)
  assert.equal(rScout.mutated, true)
  assert.equal(rScout.overriddenFrom, "openai/gpt-6.2-sol#high")
  assert.equal(scout.model, normal("scout", "openai"))

  // worker/reviewer bumped to astra -> forced back to sol
  const worker: Record<string, unknown> = { agent: "worker", model: "openai/gpt-6.3-astra#high", prompt: "fix" }
  const rWork = routeSubagentInput(state, worker)
  assert.equal(rWork.mutated, true)
  assert.equal(rWork.overriddenFrom, "openai/gpt-6.3-astra#high")
  assert.equal(worker.model, normal("worker", "openai"))

  const reviewer: Record<string, unknown> = { agent: "reviewer", model: "openai/gpt-6.3-astra#medium", prompt: "diff" }
  const rRev = routeSubagentInput(state, reviewer)
  assert.equal(rRev.mutated, true)
  assert.equal(rRev.overriddenFrom, "openai/gpt-6.3-astra#medium")
  assert.equal(reviewer.model, normal("reviewer", "openai"))

  // Exact matching same-provider model reports preserved (no spurious override)
  const exact: Record<string, unknown> = { agent: "runner", model: normal("runner", "openai"), prompt: "ok" }
  const rExact = routeSubagentInput(state, exact)
  assert.equal(rExact.mutated, false)
  assert.equal(rExact.preserved, true)
  assert.equal(rExact.overriddenFrom, undefined)

  // Cross-provider explicit model is still preserved
  const cross: Record<string, unknown> = { agent: "worker", model: "claude-agent/opus#high", prompt: "explicit" }
  const rCross = routeSubagentInput(state, cross)
  assert.equal(rCross.mutated, false)
  assert.equal(rCross.preserved, true)
  assert.equal(cross.model, "claude-agent/opus#high")
})

test("enforces same-provider overrides across cooldown recovery, google-hybrid, and all-degraded states", () => {
  // Cooldown expiry: stale activeProfile (google-ai-plan) must not let claude-agent/opus bypass runner default
  const now = 1_000
  const fb = createRouterState({
    provider: "claude-agent",
    fallbackOrder: ["claude-agent", "google-ai-plan"],
    cooldownMs: 60_000,
  })
  markDegraded(fb, "claude-agent", now)
  assert.equal(fb.activeProfile, "google-ai-plan")
  const recovered: Record<string, unknown> = { agent: "runner", model: "claude-agent/opus#high", prompt: "after cooldown" }
  const rRec = routeSubagentInput(fb, recovered, now + 61_000)
  assert.equal(rRec.mutated, true)
  assert.equal(rRec.overriddenFrom, "claude-agent/opus#high")
  assert.equal(rRec.profile, "claude-agent")
  assert.equal(recovered.model, normal("runner", "claude-agent"))

  // google-hybrid: google-ai-plan/gemini-4-neon on runner is overridden to google/gemini-3.5-flash-lite
  const hybrid = createRouterState({ provider: "google-hybrid" })
  const hRun: Record<string, unknown> = { agent: "runner", model: "google-ai-plan/gemini-4-neon#high", prompt: "gate" }
  const rHyb = routeSubagentInput(hybrid, hRun)
  assert.equal(rHyb.mutated, true)
  assert.equal(rHyb.overriddenFrom, "google-ai-plan/gemini-4-neon#high")
  assert.equal(hRun.model, normal("runner", "google-hybrid"))

  // All-degraded: same-provider explicit model is blocked instead of bypassing quota limit
  const deg = createRouterState({ provider: "openai", cooldownMs: 60_000 })
  markDegraded(deg, "openai", now)
  assert.equal(deg.activeProfile, null)
  const blocked = routeSubagentInput(deg, { agent: "runner", model: "openai/gpt-6.2-sol#high", prompt: "x" }, now + 10)
  assert.equal(blocked.blocked, true)

  // During failover: explicit model from DEGRADED primary is overridden to healthy fallback's Band 1 model
  const duringFb = createRouterState({
    provider: "claude-agent",
    fallbackOrder: ["claude-agent", "google-ai-plan"],
    cooldownMs: 60_000,
  })
  markDegraded(duringFb, "claude-agent", now)
  const degradedPrimary: Record<string, unknown> = { agent: "runner", model: "claude-agent/opus#high", prompt: "failover" }
  const rDuring = routeSubagentInput(duringFb, degradedPrimary, now + 10)
  assert.equal(rDuring.mutated, true)
  assert.equal(rDuring.overriddenFrom, "claude-agent/opus#high")
  assert.equal(rDuring.profile, "google-ai-plan")
  assert.equal(degradedPrimary.model, normal("runner", "google-ai-plan"))

  // While primary is healthy (or post-cooldown): explicit model from fallback profile is overridden to primary's Band 1
  const fallbackModel: Record<string, unknown> = { agent: "scout", model: "google-ai-plan/gemini-4-neon#high", prompt: "after" }
  const rFallback = routeSubagentInput(duringFb, fallbackModel, now + 61_000)
  assert.equal(rFallback.mutated, true)
  assert.equal(rFallback.overriddenFrom, "google-ai-plan/gemini-4-neon#high")
  assert.equal(rFallback.profile, "claude-agent")
  assert.equal(fallbackModel.model, normal("scout", "claude-agent"))

  // All-degraded across multiple profiles: explicit model from SECONDARY allowlisted profile is still blocked
  markDegraded(duringFb, "claude-agent", now + 70_000)
  markDegraded(duringFb, "google-ai-plan", now + 70_010)
  const blockedSecondary = routeSubagentInput(
    duringFb,
    { agent: "runner", model: "google-ai-plan/gemini-4-neon#high", prompt: "both down" },
    now + 70_020,
  )
  assert.equal(blockedSecondary.blocked, true)

  // Invalid band is rejected even with a cross-provider explicit model
  const badBand = routeSubagentInput(
    createRouterState({ provider: "openai" }),
    { agent: "worker", model: "claude-agent/opus#high", band: 99, prompt: "bad" },
  )
  assert.equal(badBand.blocked, true)
})
