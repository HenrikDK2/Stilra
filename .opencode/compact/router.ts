export type RoleName = "lead" | "worker" | "reviewer" | "runner" | "scout"

// One scale for every role: how hard the work is, what a mistake costs, and how well a check would show it.
export type Band = 1 | 2 | 3 | 4 | 5 | 6

export type ProfileName =
  | "claude-agent"
  | "google-ai-plan"
  | "google-hybrid"
  | "google"
  | "anthropic"
  | "openai"

export type ModelSpec = {
  providerID: string
  id: string
  variant?: string
}

export const ROLE_NAMES: readonly RoleName[] = ["lead", "worker", "reviewer", "runner", "scout"]

export const DEFAULT_DEGRADED_COOLDOWN_MS = 15 * 60 * 1000

const m = (providerID: string, id: string, variant?: string): ModelSpec =>
  variant ? { providerID, id, variant } : { providerID, id }

type Bands = readonly [ModelSpec, ModelSpec, ModelSpec, ModelSpec, ModelSpec, ModelSpec]

const claude = (provider: string, haiku: string, sonnet: string, opus: string): Bands => [
  m(provider, haiku, "medium"),
  m(provider, haiku, "high"),
  m(provider, sonnet, "medium"),
  m(provider, sonnet, "high"),
  m(provider, sonnet, "xhigh"),
  m(provider, opus, "high"),
]

// Tables: docs/agents/providers/.
export const BANDS: Record<ProfileName, Bands> = {
  "claude-agent": claude("claude-agent", "haiku", "sonnet", "opus"),
  anthropic: claude("anthropic", "claude-haiku-5-5", "claude-sonnet-5-6", "claude-opus-5-6"),
  openai: [
    m("openai", "gpt-6-luna", "max"),
    m("openai", "gpt-6.1-terra", "medium"),
    m("openai", "gpt-6.2-sol", "high"),
    m("openai", "gpt-6.2-sol", "max"),
    m("openai", "gpt-6.3-astra", "high"),
    m("openai", "gpt-6.3-astra", "max"),
  ],
  "google-ai-plan": [
    m("google-ai-plan", "gemini-3.5-flash-lite", "high"),
    m("google-ai-plan", "gemini-4-neon", "low"),
    m("google-ai-plan", "gemini-4-neon", "medium"),
    m("google-ai-plan", "gemini-4-neon", "high"),
    m("google-ai-plan", "gemini-4-neon", "xhigh"),
    // The plan has nothing stronger: band 6 is a fresh agent on the same model.
    m("google-ai-plan", "gemini-4-neon", "xhigh"),
  ],
  "google-hybrid": [
    m("google", "gemini-helium", "low"),
    m("google", "gemini-helium", "medium"),
    m("google", "gemini-helium", "high"),
    m("google", "gemini-helium", "xhigh"),
    m("google-ai-plan", "gemini-4-neon", "high"),
    m("google-ai-plan", "gemini-4-neon", "xhigh"),
  ],
  google: [
    m("google", "gemini-helium", "low"),
    m("google", "gemini-helium", "medium"),
    m("google", "gemini-helium", "high"),
    m("google", "gemini-helium", "xhigh"),
    m("google", "gemini-4-neon", "high"),
    m("google", "gemini-4-neon", "xhigh"),
  ],
}

// Used when a brief names no band.
export const ROLE_DEFAULT_BAND: Record<RoleName, Band> = {
  lead: 4,
  reviewer: 3,
  worker: 3,
  runner: 1,
  scout: 1,
}

export const isProfileName = (value: string): value is ProfileName =>
  Object.prototype.hasOwnProperty.call(BANDS, value)

export const isRoleName = (value: string): value is RoleName =>
  (ROLE_NAMES as readonly string[]).includes(value)

export type RequestedBand = { band: Band; reason?: string }

// The reason may follow in parentheses, in any words: "4 (security, unknown cause)".
const BAND_RE = /^([1-6])(?:[ \t]*\(([^()\r\n]*)\))?$/

const parseBand = (raw: unknown): RequestedBand | null => {
  const found = BAND_RE.exec(typeof raw === "number" ? String(raw) : typeof raw === "string" ? raw.trim() : "")
  return found ? { band: Number(found[1]) as Band, ...(found[2] ? { reason: found[2] } : {}) } : null
}

export const formatModelSpec = (spec: ModelSpec): string =>
  spec.variant ? `${spec.providerID}/${spec.id}#${spec.variant}` : `${spec.providerID}/${spec.id}`

const TEST_ASSERT_RE =
  /^\s*(?:AssertionError\b|test:\s|not ok\s+\d+\s+-|FAIL\s+(?:\S+\.(?:test|spec)\.\S+|test_\w+|[^\s:]+:\s*handles?\s+(?:the\s+|a\s+)?(?:429\b|rate[_\s-]*limit|quota[_\s-]*exceeded|too many requests)\b))/i

const QUOTA_ERROR_RE =
  /(?:(?:http[/\s]*\d(?:\.\d)?\s+|status[\s:=]+|code[\s:=]+|error[\s:=]+)429\b|(?<!\b(?:line|lines|ln|row|col|column|port|pid|offset|byte|bytes)\s+)(?<!:)\b429\s+(?:too many|rate|quota|resource|error\b(?!\s+(?:gracefully|handler|handling|case|test)\b))|(?<![A-Za-z0-9_])(?:rate[_\s-]*limit(?:[_\s-]*(?:error|exceeded|reached|hit))?|quota[_\s-]*(?:exceeded|exhausted|limit)|spend[_\s-]*limit|usage[_\s-]*limit|credit[_\s-]*(?:exhausted|limit|balance)|billing[_\s-]*(?:limit|hard)|insufficient[_\s-]*quota|too many requests|resource_exhausted|overloaded_error)(?![A-Za-z0-9_])(?!\s+(?:flag|field|var|variable|prop|property|boolean|state|check|test|handler|counter)\b))/i

export const isQuotaOrRateLimitError = (message: string): boolean =>
  typeof message === "string" && !TEST_ASSERT_RE.test(message) && QUOTA_ERROR_RE.test(message)

export type RouterState = {
  configuredProfile: ProfileName | null
  activeProfile: ProfileName | null
  fallbackOrder: ProfileName[]
  degradedUntil: Record<string, number>
  cooldownMs: number
}

export type RouterOptions = {
  provider?: string | null
  fallbackOrder?: readonly string[] | string | null
  cooldownMs?: number
}

const parseFallbackOrder = (
  raw: RouterOptions["fallbackOrder"],
  configured: ProfileName | null,
): ProfileName[] => {
  const list: ProfileName[] = []
  const push = (name: string) => {
    const trimmed = name.trim()
    if (isProfileName(trimmed) && !list.includes(trimmed)) list.push(trimmed)
  }
  if (configured) push(configured)
  if (typeof raw === "string") {
    for (const item of raw.split(",")) push(item)
  } else if (Array.isArray(raw)) {
    for (const item of raw) if (typeof item === "string") push(item)
  }
  return list
}

export const createRouterState = (opts: RouterOptions = {}): RouterState => {
  const rawProvider = opts.provider?.trim() ?? ""
  const configuredProfile = isProfileName(rawProvider) ? rawProvider : null
  return {
    configuredProfile,
    activeProfile: configuredProfile,
    fallbackOrder: parseFallbackOrder(opts.fallbackOrder, configuredProfile),
    degradedUntil: {},
    cooldownMs: opts.cooldownMs ?? DEFAULT_DEGRADED_COOLDOWN_MS,
  }
}

// Extracts a known harness profile from a session model hint (string or object).
export const inferProfileFromModel = (rawModel: unknown): ProfileName | null => {
  let provider = ""
  if (typeof rawModel === "string") {
    const trimmed = rawModel.trim()
    if (trimmed.includes("/")) {
      provider = trimmed.split("/")[0].trim()
    } else {
      provider = trimmed
    }
  } else if (rawModel && typeof rawModel === "object") {
    const obj = rawModel as Record<string, unknown>
    if (typeof obj.providerID === "string" && obj.providerID.trim().length > 0) {
      provider = obj.providerID.trim()
    } else if (typeof obj.provider === "string" && obj.provider.trim().length > 0) {
      provider = obj.provider.trim()
    } else if (typeof obj.modelID === "string" && obj.modelID.includes("/")) {
      provider = obj.modelID.split("/")[0].trim()
    } else if (typeof obj.id === "string" && obj.id.includes("/")) {
      provider = obj.id.split("/")[0].trim()
    }
  }
  return isProfileName(provider) ? provider : null
}

// Binds the lead session's detected provider as a strict own-provider allowlist
// only when neither HARNESS_PROVIDER nor HARNESS_FALLBACK_ORDER was configured.
export const setDetectedProfile = (
  state: RouterState,
  profile: ProfileName,
): boolean => {
  if (state.configuredProfile !== null || state.fallbackOrder.length > 0) return false
  state.activeProfile = profile
  state.fallbackOrder = [profile]
  return true
}

export type SessionRouterRegistry = {
  readonly shared: RouterState
  readonly hasExplicitConfig: boolean
  forSession: (sessionID?: string | null) => RouterState
  bindSessionModel: (sessionID: string | null | undefined, rawModel: unknown) => ProfileName | null
}

const normalizeSessionId = (raw: string | null | undefined): string | null => {
  if (typeof raw !== "string") return null
  const trimmed = raw.trim()
  if (trimmed.length === 0 || trimmed === "unknown") return null
  return trimmed
}

// Isolates auto-detected provider state per sessionID when no explicit HARNESS_PROVIDER
// or HARNESS_FALLBACK_ORDER is configured, preventing the first session from binding later ones.
export const createSessionRouterRegistry = (
  opts: RouterOptions = {},
  maxSessions = 200,
): SessionRouterRegistry => {
  const shared = createRouterState(opts)
  const hasExplicitConfig = shared.configuredProfile !== null || shared.fallbackOrder.length > 0
  const bySession = new Map<string, RouterState>()

  const getOrCreate = (id: string): RouterState => {
    const existing = bySession.get(id)
    if (existing) {
      // Refresh LRU position
      bySession.delete(id)
      bySession.set(id, existing)
      return existing
    }
    if (bySession.size >= maxSessions && maxSessions > 0) {
      const oldest = bySession.keys().next()
      if (!oldest.done) bySession.delete(oldest.value)
    }
    const created = createRouterState(opts)
    if (maxSessions > 0) bySession.set(id, created)
    return created
  }

  return {
    shared,
    hasExplicitConfig,
    forSession(sessionID) {
      if (hasExplicitConfig) return shared
      const id = normalizeSessionId(sessionID)
      if (!id) return createRouterState(opts)
      return getOrCreate(id)
    },
    bindSessionModel(sessionID, rawModel) {
      if (hasExplicitConfig) return null
      const id = normalizeSessionId(sessionID)
      if (!id) return null
      const detected = inferProfileFromModel(rawModel)
      if (!detected) return null
      const state = getOrCreate(id)
      return setDetectedProfile(state, detected) ? detected : null
    },
  }
}

const profileUsesProvider = (profile: ProfileName, providerID: string): boolean =>
  profile === providerID || BANDS[profile].some((spec) => spec.providerID === providerID)

export const isProfileHealthy = (
  state: RouterState,
  profile: ProfileName,
  nowMs = Date.now(),
): boolean => {
  const profileExpiry = state.degradedUntil[profile]
  if (typeof profileExpiry === "number" && profileExpiry > nowMs) return false
  for (const [key, expiry] of Object.entries(state.degradedUntil)) {
    if (expiry <= nowMs) continue
    if (profileUsesProvider(profile, key)) return false
  }
  return true
}

export const nextHealthyProfile = (
  state: RouterState,
  nowMs = Date.now(),
): ProfileName | null => {
  for (const profile of state.fallbackOrder) {
    if (isProfileHealthy(state, profile, nowMs)) return profile
  }
  return null
}

// Marks a provider or profile degraded and advances activeProfile to the next healthy profile.
export const markDegraded = (
  state: RouterState,
  providerOrProfile: string,
  nowMs = Date.now(),
): ProfileName | null => {
  const key = providerOrProfile.trim()
  if (key) {
    state.degradedUntil[key] = nowMs + state.cooldownMs
  }
  const next = nextHealthyProfile(state, nowMs)
  state.activeProfile = next
  return next
}

// The model of a band under the highest-priority healthy profile in the configured allowlist. Recovers to
// preferred profiles once their cooldown expires. Returns null when no profile override or failover is
// active, or when all approved profiles are degraded.
export const resolveBandModel = (
  state: RouterState,
  band: Band,
  variant?: string,
  nowMs = Date.now(),
): ModelSpec | null => {
  const hasDegraded = Object.values(state.degradedUntil).some((expiry) => expiry > nowMs)
  if (!state.configuredProfile && !state.activeProfile && !hasDegraded) return null
  if (state.fallbackOrder.length === 0) return null

  const profile = nextHealthyProfile(state, nowMs)
  state.activeProfile = profile
  if (!profile) return null
  const base = BANDS[profile][band - 1]
  return variant ? { providerID: base.providerID, id: base.id, variant } : base
}

// The band field, or the brief's first line where the dispatch tool only takes a prompt.
export const requestedSubagentBand = (input: Record<string, unknown>): unknown => {
  if (input.band != null) return input.band
  if (typeof input.prompt !== "string") return null
  return /^band:[ \t]*([^\r\n]*)/.exec(input.prompt)?.[1].trim() ?? null
}

export type RouteSubagentResult = {
  mutated: boolean
  model?: string
  overriddenFrom?: string
  role?: RoleName
  band?: Band
  profile?: ProfileName
  preserved?: boolean
  pinnedSession?: boolean
  blocked?: boolean
  reason?: string
}

// Gives a subagent the model of its band under the active healthy profile. The band is the explicit field,
// the brief's first line or the role's default; input.variant overrides the effort.
// Overrides an explicit input.model of the same provider, so that cost follows the band and nothing else;
// an explicit model of another provider is kept.
// Never switches an existing session mid-patch, and blocks instead of falling back to an
// unapproved provider when all allowlisted profiles are degraded.
export const routeSubagentInput = (
  state: RouterState,
  input: Record<string, unknown> | null | undefined,
  nowMs = Date.now(),
): RouteSubagentResult => {
  if (!input || typeof input !== "object") return { mutated: false }
  const rawRole =
    typeof input.agent === "string"
      ? input.agent
      : typeof input.subagent === "string"
        ? input.subagent
        : typeof input.subagent_type === "string"
          ? input.subagent_type
          : null
  const validRole = rawRole && isRoleName(rawRole) ? rawRole : undefined

  if (typeof input.sessionID === "string" && input.sessionID.trim().length > 0) {
    return { mutated: false, pinnedSession: true, ...(validRole ? { role: validRole } : {}) }
  }
  const explicitModel = typeof input.model === "string" ? input.model.trim() : ""
  if (!validRole) {
    if (explicitModel.length > 0) {
      return { mutated: false, preserved: true }
    }
    return { mutated: false }
  }

  const requestedBand = requestedSubagentBand(input)
  const requested = parseBand(requestedBand)
  const refuse = (reason: string): RouteSubagentResult => ({ mutated: false, blocked: true, role: validRole, reason })
  if (requestedBand !== null && !requested) {
    return refuse(`BLOCKED: invalid band '${String(requestedBand).slice(0, 40)}' (expected 1 to 6, alone on the first line)`)
  }
  if (requested?.band === 6 && !(requested.reason ?? "").split(/[,;]/).some(part => /^failed-5(?:[:\s]|$)/.test(part.trim()))) {
    return refuse("BLOCKED: band 6 is only for work that failed at band 5. If it did, begin the brief with: band: 6 (failed-5)")
  }
  const band = requested?.band ?? ROLE_DEFAULT_BAND[validRole]

  let overriddenFrom: string | undefined
  if (explicitModel.length > 0) {
    const requestedProvider = explicitModel.includes("/") ? explicitModel.split("/")[0].trim() : ""
    const inAllowlist =
      requestedProvider.length > 0 &&
      state.fallbackOrder.some((profile) => profileUsesProvider(profile, requestedProvider))
    if (!inAllowlist) {
      return { mutated: false, preserved: true, role: validRole }
    }
    overriddenFrom = explicitModel
  }
  const variant =
    typeof input.variant === "string" && input.variant.trim().length > 0
      ? input.variant.trim()
      : undefined
  const spec = resolveBandModel(state, band, variant, nowMs)
  if (!spec || !state.activeProfile) {
    const hasDegraded = Object.values(state.degradedUntil).some((expiry) => expiry > nowMs)
    if (state.fallbackOrder.length > 0 && (state.configuredProfile !== null || hasDegraded)) {
      return {
        mutated: false,
        blocked: true,
        reason: `BLOCKED: no healthy approved provider in allowlist [${state.fallbackOrder.join(", ")}]`,
        role: validRole,
      }
    }
    return { mutated: false }
  }

  const formatted = formatModelSpec(spec)
  if (overriddenFrom && overriddenFrom === formatted) {
    return {
      mutated: false,
      preserved: true,
      model: formatted,
      role: validRole,
      band,
      profile: state.activeProfile,
    }
  }
  input.model = formatted
  return {
    mutated: true,
    model: formatted,
    ...(overriddenFrom ? { overriddenFrom } : {}),
    role: validRole,
    band,
    profile: state.activeProfile,
  }
}

// Infers which provider/profile failed from an error message or model reference.
export const inferProviderFromError = (
  message: string,
  currentProfile: ProfileName | null,
  modelHint?: unknown,
): string => {
  if (typeof modelHint === "string" && modelHint.includes("/")) {
    const provider = modelHint.split("/")[0]!.trim()
    if (provider.length > 0) return provider
  }
  if (modelHint && typeof modelHint === "object") {
    const obj = modelHint as Record<string, unknown>
    if (typeof obj.providerID === "string" && obj.providerID.trim().length > 0) {
      return obj.providerID.trim()
    }
    if (typeof obj.provider === "string" && obj.provider.trim().length > 0) {
      return obj.provider.trim()
    }
    if (typeof obj.modelID === "string" && obj.modelID.includes("/")) {
      const provider = obj.modelID.split("/")[0]!.trim()
      if (provider.length > 0) return provider
    }
    if (typeof obj.id === "string" && obj.id.includes("/")) {
      const provider = obj.id.split("/")[0]!.trim()
      if (provider.length > 0) return provider
    }
  }
  const lower = message.toLowerCase()
  if (lower.includes("claude-agent")) return "claude-agent"
  if (lower.includes("google-ai-plan")) return "google-ai-plan"
  if (lower.includes("anthropic") || lower.includes("claude")) return currentProfile === "anthropic" ? "anthropic" : "claude-agent"
  if (lower.includes("gemini") || lower.includes("google")) return currentProfile === "google" ? "google" : "google-ai-plan"
  if (lower.includes("openai") || lower.includes("gpt-")) return "openai"
  return currentProfile ?? "claude-agent"
}
