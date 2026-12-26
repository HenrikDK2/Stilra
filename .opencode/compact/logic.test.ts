import assert from "node:assert/strict"
import { test } from "node:test"
import {
  FAILURE_STREAK_LIMIT,
  HAIKU_THRESHOLD,
  applyUnifiedDiffStub,
  firstDelivery,
  trimOverlapRead,
  isCompleteNumberedRead,
  isDiffStub,
  THRESHOLD,
  buildStepMetric,
  contextOf,
  detectFailureStreak,
  detectStuck,
  extractReadKey,
  extractToolOutput,
  groupPaths,
  isExecTool,
  isMutatingTool,
  isToolFailure,
  nativeReadRange,
  placeNotices,
  setBounded,
  shouldCompact,
  CLOUD_THRESHOLD,
  GPT_THRESHOLD,
  isCloud,
  thresholdForModel,
  trackStorm,
  ttlSeconds,
  type StepRow,
  type StormState,
} from "./logic.ts"
import { Archive, captureKind } from "./receipts.ts"
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import path from "node:path"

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

test("only verified complete text is eligible on first delivery", async t => {
  const dir = mkdtempSync(path.join(tmpdir(),"records-"))
  t.after(()=>rmSync(dir,{recursive:true,force:true}))
  const file = path.join(dir,"session.jsonl")
  const archive = new Archive()
  const output = "hello\n".repeat(200)
  const row = {sessionID:"s",callID:"c",tool:"shell",args:"{}",ts:"now",worktree:dir,
    output,chars:output.length,failed:false,capture:"host" as const}
  const id = await archive.append(file,row)
  assert.ok(id)
  assert.equal(await archive.append(file,row),id)
  assert.equal(readFileSync(file,"utf8").trim().split("\n").length,1)
  const ids = await Promise.all(["a","b","a"].map(callID=>archive.append(file,{...row,callID})))
  assert.ok(ids.every(Boolean))
  assert.equal(ids[0],ids[2])
  assert.notEqual(ids[0],ids[1])
  assert.equal(readFileSync(file,"utf8").trim().split("\n").length,3)
  const result = {content:[{type:"text",text:output}],metadata:{exit:0,truncated:false}}
  assert.ok(firstDelivery("shell","git ls-files",result,output,id)?.includes(id))
  assert.equal(firstDelivery("read",null,result,output,id),undefined)
  assert.equal(firstDelivery("shell","bin/agent log read abc",result,output,id),undefined)
  assert.equal(firstDelivery("shell","git ls-files",result,output),undefined)
  for (const metadata of [{exit:1,truncated:false},{exit:0,truncated:true},{}])
    assert.equal(firstDelivery("shell","git ls-files",{...result,metadata},output,id),undefined)
  assert.equal(captureKind({result:{metadata:{outputPath:"x"}}},output),"partial")
  assert.equal(captureKind({result:{metadata:{complete:false}}},output),"partial")
  assert.equal(captureKind({result:{output:{partial:true}}},output),"partial")
  assert.equal(firstDelivery("shell","git ls-files",{...result,content:[...result.content,{type:"image"}]},output,id),undefined)
  assert.equal(isToolFailure({status:"completed",result:{metadata:{exit:1}}},output),true)
  assert.equal(archive.resolve("s",row,output+"!"),undefined)
  writeFileSync(file,"corrupt\n")
  assert.equal(archive.resolve("s",row,output),undefined)
  assert.equal(await archive.append(file,{...row,capture:"partial"}),undefined)
  assert.equal(await archive.append(file,{...row,failed:true}),undefined)
  assert.equal(await archive.append(file,{...row,callID:undefined}),undefined)
  await assert.rejects(archive.append(dir,row))
})

test("groups a file listing by folder without losing a name", () => {
  const id = "a".repeat(32)
  const send = (command: string, text: string, exit = 0) =>
    firstDelivery("shell",command,{content:[{type:"text",text}],metadata:{exit,truncated:false}},text,id)
  const files = ["README.md",...Array.from({length:30},(_,i)=>`src/components/error-${i}.ts`),"src/index.ts"]
  const out = send("git ls-files src",files.join("\n")+"\n") ?? ""
  assert.equal(out,`[32 files by folder]\n./ README.md\nsrc/components/ ${Array.from({length:30},(_,i)=>`error-${i}.ts`).join(" ")}\nsrc/ index.ts`)
  const back = out.split("\n").slice(1).flatMap(line => {
    const [folder,...names] = line.split(" ")
    return names.map(name => (folder === "./" ? "" : folder)+name)
  })
  assert.deepEqual(back,files)
  assert.ok(out.length < files.join("\n").length*0.6)
  assert.equal(send("git ls-files","a.ts\nb.ts\n"),undefined,"short output is unchanged")
  assert.equal(send("git ls-files src",files.join("\n"),1),undefined)
  // Ambiguous or very long listings keep the recoverable excerpt.
  assert.match(send("git ls-files",files.map(f=>f.replace("error","a b")).join("\n")) ?? "",/chars total; bin\/agent log read/)
  assert.match(send("git ls-files",Array.from({length:500},(_,i)=>`src/inventory-${i}.md`).join("\n")) ?? "",/chars total; bin\/agent log read/)
})

test("only complete, byte-identical numbered tails can point into a visible read", () => {
  const id = "a".repeat(32)
  const lines = Array.from({length:80},(_,i)=>`${i+1}: value ${i}  `)
  const source = `Read file file.ts, lines 1-80\n${lines.join("\n")}`
  const tail = `Read file file.ts, lines 8-80\n${lines.slice(7).join("\n")}`
  const send = (text:string,prior?:string,truncated=false,receipt=id) =>
    firstDelivery("read",null,{content:[{type:"text",text}],metadata:{truncated}},text,receipt,false,prior)
  assert.equal(send(tail,source),
    `Read file file.ts, lines 8-80\n${lines[7]}\n[lines 9-79: see latest retained read 1-80; bin/agent log read ${id} --kind record]\n${lines[79]}`)
  assert.equal(send(tail),undefined)
  assert.equal(send(tail,source,true),send(tail,source),"a whole page of a longer file")
  for (const flag of [{partial:true},{complete:false},{outputPath:"x"},{fullOutputPath:"x"}])
    assert.equal(firstDelivery("read",null,{content:[{type:"text",text:tail}],metadata:{truncated:true,...flag}},tail,id,false,source),undefined)
  assert.equal(send(tail,source,false,""),undefined)
  assert.equal(send(tail,source.replace("2: value","3: value")),undefined)
  for (const change of [tail.replace("file.ts","other.ts"),tail.replace("8-80","8-79"),
    tail.replace("value 45  ","value 45 "),tail.replace("value 45","edited"),
    tail.replace("8-80","9-80"),tail+"\nextra",source])
    assert.equal(send(change,source),undefined)
  for (const warning of ["FAIL","error","log=abc","receipt"])
    assert.equal(send(tail.replace("value 45",warning),source.replace("value 45",warning)), send(tail,source))
})

test("extracts OpenCode V2 execute.after outputs and detects failures without leading space", () => {
  assert.equal(extractToolOutput({ status: "completed", result: { output: "hello" } }), "hello")
  assert.equal(extractToolOutput({ status: "completed", result: { value: "val" } }), "val")
  assert.equal(
    extractToolOutput({ status: "completed", result: { content: [{ type: "text", text: "a" }, { type: "text", text: "b" }] } }),
    "a\nb",
  )
  assert.equal(extractToolOutput({ status: "error", error: { message: "boom" } }), "boom")
  assert.equal(extractToolOutput({ output: "legacy" }), "legacy")

  assert.equal(isToolFailure({ status: "error" }, ""), true)
  assert.equal(isToolFailure({ status: "completed" }, "error[E0308]: mismatched types"), true)
  assert.equal(isToolFailure({ status: "completed" }, "FAIL test_foo"), true)
  assert.equal(isToolFailure({ status: "completed" }, "command failed"), true)
  assert.equal(isToolFailure({ status: "completed" }, "exit code 2"), true)
  assert.equal(isToolFailure({ status: "completed" }, "ok: 10 passed; 0 failed"), false)
  assert.equal(isToolFailure({ status: "completed" }, "tests will fail when broken"), false)
  assert.equal(isToolFailure({ status: "completed" }, "FAIL test_foo", false), false)
  assert.equal(isExecTool("shell"), true)
  assert.equal(isExecTool("subagent"), true)
  assert.equal(isExecTool("read"), false)
})

test("setBounded caps map size and evicts oldest entry", () => {
  const m = new Map<string, number>()
  setBounded(m, "a", 1, 3)
  setBounded(m, "b", 2, 3)
  setBounded(m, "c", 3, 3)
  // Touch "a" so "b" becomes oldest
  setBounded(m, "a", 10, 3)
  setBounded(m, "d", 4, 3)
  assert.equal(m.size, 3)
  assert.equal(m.has("b"), false)
  assert.equal(m.get("a"), 10)
  assert.equal(m.get("c"), 3)
  assert.equal(m.get("d"), 4)
})

test("detects three consecutive identical failing tool calls", () => {
  const sig = { tool: "shell", argsKey: "<verify-cmd>", failed: true }
  assert.equal(detectStuck([sig, sig]), null)
  assert.deepEqual(detectStuck([sig, sig, sig]), sig)
  assert.equal(detectStuck([sig, { ...sig, failed: false }, sig]), null)
})

test("raises compaction threshold in the cloud, but never past a price limit", () => {
  for (const cloud of [false, true]) {
    assert.equal(thresholdForModel("anthropic/claude-haiku-5-5", cloud), HAIKU_THRESHOLD)
    assert.equal(thresholdForModel("openai/gpt-6.3-astra", cloud), GPT_THRESHOLD)
    assert.equal(thresholdForModel(null, cloud), GPT_THRESHOLD)
  }
  assert.equal(thresholdForModel("anthropic/claude-sonnet-5-6", false), THRESHOLD)
  assert.equal(thresholdForModel("anthropic/claude-sonnet-5-6", true), CLOUD_THRESHOLD)
  assert.ok(HAIKU_THRESHOLD < 100_000 && GPT_THRESHOLD < 272_000)
  assert.equal(isCloud({}), false)
  assert.equal(isCloud({ CLAUDE_CODE_REMOTE: "true" }), true)
  assert.equal(isCloud({ CLAUDE_CODE_REMOTE: "true", HARNESS_CLOUD: "0" }), false)
  assert.equal(isCloud({ HARNESS_CLOUD: "1" }), true)
})

test("lowers compaction threshold for Haiku pricing cliff", () => {
  assert.equal(thresholdForModel("anthropic/claude-haiku-5-5"), HAIKU_THRESHOLD)
  assert.equal(thresholdForModel("claude-agent/haiku"), HAIKU_THRESHOLD)
  assert.equal(shouldCompact(t(HAIKU_THRESHOLD - 1), new Set(), "h", HAIKU_THRESHOLD), false)
  assert.equal(shouldCompact(t(HAIKU_THRESHOLD), new Set(), "h", HAIKU_THRESHOLD), true)
})

test("detects varying-command failure streak and normalized read keys", () => {
  const fails = Array.from({ length: FAILURE_STREAK_LIMIT }, (_, i) => ({
    tool: "shell",
    argsKey: `cmd-${i}`,
    failed: true,
  }))
  assert.equal(detectFailureStreak(fails.slice(0, -1)), null)
  assert.equal(detectFailureStreak(fails)?.argsKey, `cmd-${FAILURE_STREAK_LIMIT - 1}`)
  assert.equal(detectFailureStreak([...fails.slice(0, -1), { tool: "shell", argsKey: "ok", failed: false }]), null)

  assert.equal(extractReadKey("read", { filePath: "src/a.ts", offset: 10, limit: 30 }), "src/a.ts:10-30")
  assert.equal(extractReadKey("read", { filePath: "./src/a.ts" }), extractReadKey("read", { filePath: "src/a.ts" }))
  assert.equal(extractReadKey("read", { filePath: "././src/a.ts" }), "src/a.ts:-")
  assert.equal(extractReadKey("read", { filePath: "./" }), null)
  assert.equal(extractReadKey("view_file", { AbsolutePath: "/x/b.md", StartLine: 1, EndLine: 20 }), "/x/b.md:1-20")
  assert.equal(extractReadKey("shell", { command: "ls" }), null)
  assert.equal(isMutatingTool("edit"), true)
  assert.equal(isMutatingTool("shell"), true)
  assert.equal(isMutatingTool("read"), false)
})

test("native read aliases keep exact ranges and extra options distinct", () => {
  const range = nativeReadRange({path:"src/a",limit:20})
  assert.deepEqual(range,nativeReadRange({offset:1,limit:20,path:"src/a"}))
  for (const extra of [{offset:2},{limit:21},{path:"src/a "},{path:"a/../src/a"},{mode:"other"}])
    assert.notDeepEqual(range,nativeReadRange({path:"src/a",limit:20,...extra}))
})

test("builds structured step metric with honest null output and optional model/branch", () => {
  const m = buildStepMetric(
    "s1",
    { input: 10, output: 5, cache: { read: 20, write: 3 } },
    900,
    false,
    false,
    "2026-12-18T00:00:00Z",
    { model: "google-ai-plan/gemini-4-neon", branch: "harness-hardening" },
  )
  assert.equal(m.context, 33)
  assert.equal(m.maskedChars, 900)
  assert.equal(m.output, 5)
  assert.equal(m.model, "google-ai-plan/gemini-4-neon")
  assert.equal(m.branch, "harness-hardening")

  const missingOut = buildStepMetric(
    "s2",
    { input: 100, cache: { read: 50, write: 10 } },
    0,
    false,
    false,
    "2026-12-18T00:00:00Z",
  )
  assert.equal(missingOut.output, null)
  assert.equal("model" in missingOut, false)
  assert.equal("branch" in missingOut, false)

  const zeroOut = buildStepMetric(
    "s3",
    { input: 10, output: 0, cache: { read: 0, write: 0 } },
    0,
    false,
    false,
    "2026-12-18T00:00:00Z",
  )
  assert.equal(zeroOut.output, 0)
})

test("reads configured cache lifetimes", () => {
  assert.deepEqual(["1h","5m","90s","1500ms","2d"].map(ttlSeconds),[3600,300,90,1,172800])
  assert.deepEqual(["", "0m", "h", "1 h", 5, undefined].map(ttlSeconds),Array(6).fill(undefined))
})

type StepCase = { name: string; rows: StepRow[]; classes: string[]; alerts: number[] }
for (const item of JSON.parse(readFileSync(new URL("./steps.fixture.json", import.meta.url), "utf8")) as StepCase[]) {
  test(`step classes: ${item.name}`, () => {
    let state: StormState = { streak: 0, tokens: 0 }
    const kinds: string[] = []
    const alerts: number[] = []
    item.rows.forEach((row, index) => {
      const step = trackStorm(state, row)
      state = step.state
      kinds.push(step.kind)
      if (step.alert) alerts.push(index)
    })
    assert.deepEqual(kinds, item.classes)
    assert.deepEqual(alerts, item.alerts)
  })
}

test("the reconstructed trace raises one alert with the tokens it had resent", () => {
  let state: StormState = { streak: 0, tokens: 0 }
  const alerts: StormState[] = []
  for (const line of readFileSync(new URL("./storm-reconstruction.fixture.jsonl", import.meta.url), "utf8").trim().split("\n")) {
    const step = trackStorm(state, JSON.parse(line) as StepRow)
    state = step.state
    if (step.alert) alerts.push(step.state)
  }
  assert.equal(alerts.length, 1)
  assert.equal(alerts[0].streak, 3)
  assert.equal(alerts[0].tokens, 3 * 138_003)
})

test("authoritative exit 0 overrides output text failure heuristics, and non-positive cacheTtl falls back to default", () => {
  assert.equal(isToolFailure({ status: "completed", result: { metadata: { exit: 0 } } }, "FAIL error[E0308]: command failed"), false)
  assert.equal(isToolFailure({ status: "completed", result: { metadata: { exit: 2 } } }, "ok"), true)
  const prev: StepRow = { ts: "2026-01-01T00:00:00Z", input: 100, cacheRead: 100, cacheWrite: 0, model: "openai/gpt-6.2-sol" }
  const next: StepRow = { ts: "2026-01-01T00:01:00Z", input: 100, cacheRead: 100, cacheWrite: 0, model: "openai/gpt-6.2-sol", cacheTtl: -60 }
  assert.equal(trackStorm({ previous: prev, streak: 0, tokens: 0 }, next).kind, "warm")
})

test("thresholdForModel defaults unknown strings to GPT_THRESHOLD and recognizes known non-cliff families", () => {
  for (const model of [
    "anthropic/claude-sonnet-5-6",
    "anthropic/claude-opus-5-6",
    "claude-agent/sonnet#high",
    "claude-agent/opus",
    "claude-fable",
    "google-ai-plan/gemini-4-neon#high",
    "google/gemini-helium#medium",
  ]) {
    assert.equal(thresholdForModel(model, false), THRESHOLD, model)
    assert.equal(thresholdForModel(model, true), CLOUD_THRESHOLD, model)
  }
  for (const unknown of ["mystery/model-x", "google-ai-plan/gemini-3.5-flash-lite", "", "openai/gpt-6.2-sol", undefined, null]) {
    assert.equal(thresholdForModel(unknown, false), GPT_THRESHOLD, String(unknown))
    assert.equal(thresholdForModel(unknown, true), GPT_THRESHOLD, String(unknown))
  }
})

test("firstDelivery preserves extra text note blocks, widens git commit logs, and raises GROUPED_MAX to 3600", () => {
  const id = "b".repeat(32)
  const listing = Array.from({ length: 120 }, (_, i) => `src/components/widget-item-${i}.ts`).join("\n") + "\n"
  const resultWithNote = {
    content: [{ type: "text", text: listing }, { type: "text", text: "bin/agent ran: extra note" }],
    metadata: { exit: 0, truncated: false },
  }
  const grouped = firstDelivery("shell", "git ls-files src", resultWithNote, listing, id)
  assert.ok(grouped && grouped.startsWith("[120 files by folder]") && grouped.length > 2000 && grouped.length <= 3600)
  // Tool output that itself had two text blocks has extracted text !== content[0].text, so it is untouched.
  assert.equal(
    firstDelivery("shell", "git ls-files src", resultWithNote, listing + "\nbin/agent ran: extra note", id),
    undefined,
  )

  const commitLog = Array.from(
    { length: 20 },
    (_, i) => `${(0x1000000 + i).toString(16)} fix error handling in parser module case ${i}`,
  ).join("\n") + "\n"
  for (const cmd of [
    "git log --oneline -n 20",
    "git -C sub/dir log --oneline --max-count=20",
    "git --no-pager rev-list --count=20 HEAD",
    "git --no-pager shortlog -sn",
  ]) {
    const out = firstDelivery("shell", cmd, { content: [{ type: "text", text: commitLog }], metadata: { exit: 0, truncated: false } }, commitLog, id)
    assert.ok(out && out.includes(`bin/agent log read ${id} --kind record`), cmd)
  }
  assert.equal(
    firstDelivery("shell", "git log --oneline -n 20", { content: [{ type: "text", text: commitLog }], metadata: { exit: 1, truncated: false } }, commitLog, id),
    undefined,
  )
})

test("retainedTail collapses strict interior sub-ranges only when byte-identical", () => {
  const id = "c".repeat(32)
  const lines = Array.from({ length: 80 }, (_, i) => `${i + 1}: item ${i} value`)
  const source = `Read file mod.ts, lines 1-80\n${lines.join("\n")}`
  const interior = `Read file mod.ts, lines 10-50\n${lines.slice(9, 50).join("\n")}`
  const res = firstDelivery(
    "read",
    null,
    { content: [{ type: "text", text: interior }], metadata: { truncated: false } },
    interior,
    id,
    false,
    source,
  )
  assert.equal(
    res,
    `Read file mod.ts, lines 10-50\n${lines[9]}\n[lines 11-49: see latest retained read 1-80; bin/agent log read ${id} --kind record]\n${lines[49]}`,
  )
  const altered = interior.replace("item 25 value", "item 25 edited")
  assert.equal(
    firstDelivery("read", null, { content: [{ type: "text", text: altered }], metadata: { truncated: false } }, altered, id, false, source),
    undefined,
  )
})

test("unifiedDiffStub emits compact lossless diff stubs for >=600 char files and respects streak limit", () => {
  const id = "d".repeat(32)
  const rawBase = Array.from({ length: 80 }, (_, i) => {
    if (i === 5) return "+literal plus error line"
    if (i === 6) return ""
    if (i === 7) return "-literal minus line"
    return `export const row_${i} = "padding-content-${i}-value";`
  })
  const make = (rows: string[]) => `Read file big.ts, lines 1-${rows.length}\n${rows.map((r, i) => `${i + 1}: ${r}`).join("\n")}`
  const base = make(rawBase)
  assert.ok(base.length >= 1200)

  // Edit + insertion (shifting subsequent line numbers) + deletion far apart.
  const rawNext = [...rawBase]
  rawNext[10] = 'export const row_10 = "updated-value";'
  rawNext.splice(11, 0, 'export const inserted = "new";')
  rawNext.splice(60, 1)
  const next = make(rawNext)
  const result = { content: [{ type: "text", text: next }], metadata: { truncated: false } }

  const stub = firstDelivery("read", null, result, next, id, false, base, base, 0)
  assert.ok(stub && isDiffStub(stub), "expected diff stub")
  assert.ok(stub.length < next.length * 0.3, `stub ${stub.length} must be < 30% of ${next.length}`)
  assert.ok(stub.includes(`bin/agent log read ${id} --kind record`))
  assert.equal(applyUnifiedDiffStub(base, stub), next, "must reconstruct byte-identically")

  // Streak 3 still emits; streak 4 stops.
  assert.ok(firstDelivery("read", null, result, next, id, false, base, base, 3))
  assert.equal(firstDelivery("read", null, result, next, id, false, base, base, 4), undefined)

  // Heavily modified file (>= 30%) falls back to full output.
  const rawHeavy = rawBase.map((r, i) => (i % 2 === 0 ? `${r} // heavily changed` : r))
  const heavy = make(rawHeavy)
  assert.equal(
    firstDelivery("read", null, { content: [{ type: "text", text: heavy }], metadata: { truncated: false } }, heavy, id, false, base, base, 0),
    undefined,
  )

  // Small file (< 600 chars) does not emit diff stub.
  const smallBase = make(rawBase.slice(0, 10))
  const smallNext = make([...rawBase.slice(0, 9), "changed"])
  assert.ok(smallNext.length < 600)
  assert.equal(
    firstDelivery("read", null, { content: [{ type: "text", text: smallNext }], metadata: { truncated: false } }, smallNext, id, false, smallBase, smallBase, 0),
    undefined,
  )
})

test("groupPaths avoids ./ collisions and git log keeps DIAGNOSTIC on non-log output", () => {
  assert.equal(groupPaths("./a.ts\na.ts\n"), null)

  const id = "e".repeat(32)
  const fakeLog = "error: something broke fatally\n" + "more diagnostic details\n".repeat(40)
  assert.equal(
    firstDelivery("shell", "git log --oneline -n 20", { content: [{ type: "text", text: fakeLog }], metadata: { exit: 0, truncated: false } }, fakeLog, id),
    undefined,
  )
})

test("a Claude model named without its vendor idles after five minutes", () => {
  const kind = (model: string, minutes: number) => {
    const row = (at: number): StepRow => ({ ts: new Date(at * 60_000).toISOString(), input: 100, cacheRead: 100, cacheWrite: 0, model })
    return trackStorm({ previous: row(0), streak: 0, tokens: 0 }, row(minutes)).kind
  }
  for (const model of ["claude-agent/opus", "opus", "sonnet-5-6", "x/haiku#high", "Fable", "anthropic/claude-3"])
    assert.deepEqual([kind(model, 4), kind(model, 6)], ["warm", "idle"], model)
  for (const model of ["openai/gpt-6.2-sol", "google/gemini-helium"]) assert.deepEqual([kind(model, 6), kind(model, 31)], ["warm", "idle"], model)
})

const numbered = (start: number, rows: string[], file = "big.ts") =>
  `Read file ${file}, lines ${start}-${start + rows.length - 1}\n${rows.map((row, i) => `${start + i}: ${row}`).join("\n")}`
const more = (next: number) => `\n[Output truncated. Continue reading with offset: ${next}]`
const rowsOf = (count: number, tag = "row") => Array.from({ length: count }, (_, i) => `export const ${tag}_${i} = "padding-${i}-value"`)
const deliver = (text: string, covers?: string, truncated = false) =>
  firstDelivery("read", null, { content: [{ type: "text", text }], metadata: { truncated } }, text, "f".repeat(32), false, covers, covers, 0)

test("a numbered read is complete only with every line, and at most the host's own footer", () => {
  const page = numbered(10, ["a", "", "[output truncated]", "Read file x, lines 1-2"])
  assert.equal(isCompleteNumberedRead(page), true)
  assert.equal(isCompleteNumberedRead(page + more(14)), true)
  for (const text of [
    "", "plain", page + more(13), page + more(15), page + "\n", page + more(14) + "\n", page + more(14) + more(14),
    page + "\n[Output truncated.]", page + "\n... [truncated]", page.replace("11: ", "12: "), page.replace("10-13", "10-14"),
    page.replace("\n11: ", ""), numbered(10, ["a"]).replace("10-10", "10-9"), page.replace("Read file", "Read files"),
    page.replace("\n12: ", more(12) + "\n12: "),
  ]) assert.equal(isCompleteNumberedRead(text), false, JSON.stringify(text.slice(-90)))
})

test("a page's footer survives a retained tail and a diff stub", () => {
  const rows = rowsOf(80)
  const base = numbered(1, rows) + more(81)
  const tail = numbered(20, rows.slice(19, 60)) + more(61)
  assert.equal(deliver(tail, base, true),
    `Read file big.ts, lines 20-60\n20: ${rows[19]}\n[lines 21-59: see latest retained read 1-80; bin/agent log read ${"f".repeat(32)} --kind record]\n60: ${rows[59]}${more(61)}`)
  const edited = [...rows]
  edited[40] = "changed"
  for (const prior of [base, numbered(1, rows)]) for (const text of [numbered(1, edited), numbered(1, edited) + more(81)]) {
    const stub = deliver(text, prior, true)
    assert.ok(stub && isDiffStub(stub))
    assert.equal(applyUnifiedDiffStub(prior, stub), text)
  }
  // A footer with another number is not a footer, so the stub is not valid.
  const stub = deliver(numbered(1, edited) + more(81), base, true)!
  assert.equal(applyUnifiedDiffStub(base, stub.replace("offset: 81", "offset: 82")), undefined)
})

test("diff stubs round-trip interior pages, boundary edits and numbered literals", () => {
  const rows = rowsOf(180)
  const base = numbered(13, rows) + more(193)
  for (const offset of [0, 1, 53, 100]) {
    const start = 13 + offset
    for (const position of [0, 19, 79]) {
      for (const change of ["", " \t\r", "😀", "+", "-", "@@ -1 +1 @@", "[Output truncated. Continue reading with offset: 23]"]) {
        const changed = rows.slice(offset, offset+80)
        changed[position] = change
        changed.splice(30, 0, "new")
        changed.splice(60, 1)
        const text = numbered(start, changed) + more(start + changed.length)
        const stub = deliver(text, base, true)
        assert.ok(stub && isDiffStub(stub))
        assert.equal(applyUnifiedDiffStub(base, stub), text)
        assert.equal(applyUnifiedDiffStub(base, stub.replace(/ \+\d+,/, " +999,")), undefined)
      }
    }
  }
  const short = rows.slice(0, 19)
  short[10] = "changed"
  const text = numbered(13, short)
  const stub = deliver(text, base)
  assert.ok(text.length >= 600 && text.length < 1200 && stub && stub.length < 0.55 * text.length)
  assert.equal(applyUnifiedDiffStub(base, stub), text)
})

test("overlap elides only long matching runs, preserving changes, unread rows and footer", () => {
  const rows = rowsOf(130)
  const covers = [numbered(1, rows.slice(0,60)), numbered(75, rows.slice(74,94))]
  const changed = rows.slice(10)
  changed[22] += " "
  const raw = numbered(11, changed) + more(131)
  const trimmed = trimOverlapRead(raw, covers.reverse(), "recover")!
  assert.ok(trimmed.endsWith(more(131)))
  assert.equal(trimmed.match(/see latest/g)?.length, 3)
  assert.ok(trimmed.includes("33: " + changed[22] + "\n"))
  const restored = trimmed.replace(/^\[lines (\d+)-(\d+): see latest retained read \d+-\d+; recover\]$/gm,
    (_, start, end) => rows.slice(+start-1, +end).map((row, i) => `${+start+i}: ${row}`).join("\n"))
  assert.equal(restored, raw)
  assert.equal(trimOverlapRead(raw, [numbered(75, rows.slice(74,93))], "recover"), undefined)
  assert.equal(trimOverlapRead(raw, [numbered(75, rows.slice(74,94),"other")], "recover"), undefined)
  const tiny = Array(30).fill("a")
  assert.equal(trimOverlapRead(numbered(1,tiny), [numbered(1,tiny.slice(0,20))], "recover"), undefined)
})

test("exit 1 only means no matches for a plain bin/agent find with no diagnostic", () => {
  const failed = (command:string,output="",exit=1) =>
    isToolFailure({status:"completed",result:{metadata:{exit}}},output,true,command)
  for (const option of ["","--as=grep ","--as=rg ","--as=fgrep ","--as=egrep ","--as=git grep "]) {
    const command = "bin/agent find " + option + "abc ."
    for (const output of ["","(no output)\nExit code: 1","agent: no matches\n"])
      assert.equal(failed(command,output),false)
    for (const output of ["usage: bin/agent","agent: path not found","agent: no matches\nerror"])
      assert.equal(failed(command,output),true)
    assert.equal(failed(command,"",2),true)
  }
  for (const command of ["bin/agent find","bin/agent find --as=find x","rg x","bin/agent find x; exit 1",
    "bin/agent find x && pwd","bin/agent find x || false","bin/agent find x | false","bin/agent find $(exit 1)"])
    assert.equal(failed(command),true,command)
})

test("an insertion still yields a reversible diff, while a pure extension shows numbered new rows", () => {
  const rows = rowsOf(80)
  const base = numbered(100,rows)
  const extension = deliver(numbered(100,[...rows,"new"]),base)
  assert.ok(extension?.endsWith("\n180: new") && extension.includes("see latest retained"))
  for (const index of [0,20,45,79]) {
    const changed = [...rows]
    changed.splice(index,0,"new")
    const text = numbered(100,changed)+more(181)
    const stub = deliver(text,base)
    assert.ok(stub && isDiffStub(stub))
    assert.equal(applyUnifiedDiffStub(base,stub),text)
  }
})

test("multi-hunk 2000-line diff stub bounds Myers trace copies, trimOverlapRead preserves digit boundaries, and empty-anchor placeNotices skips Map.get", () => {
  const mk = (n: number, mut: Record<number, string> = {}) =>
    `Read file src/big.ts, lines 1-${n}\n` +
    Array.from({ length: n }, (_, i) => `${i + 1}: ${mut[i] ?? `const item_${i} = compute(${i}, "val");`}`).join("\n")
  const base = mk(2000)
  const mut: Record<number, string> = {}
  for (let k = 0; k < 25; k++) mut[50 + k * 75] = `const updated_${k} = ${k};`
  const next = mk(2000, mut)
  const id = "c".repeat(32)
  let int32Elems = 0
  const origI32Slice = Int32Array.prototype.slice
  Int32Array.prototype.slice = function (this: Int32Array, ...args: Parameters<Int32Array["slice"]>) {
    const res = origI32Slice.apply(this, args)
    int32Elems += res.length
    return res
  }
  let stub: string | undefined
  try {
    stub = firstDelivery("read", undefined, { content: [{ type: "text", text: next }], metadata: { truncated: false } }, next, id, false, [base], base, 0)
  } finally {
    Int32Array.prototype.slice = origI32Slice
  }
  assert.ok(stub && isDiffStub(stub))
  assert.equal(applyUnifiedDiffStub(base, stub), next)
  assert.ok(int32Elems <= 4000, `expected <=4000 Int32Array elements copied, got ${int32Elems}`)

  // trimOverlapRead across 1->2->3->4 digit line-number boundaries preserves anchors and exact byte savings.
  const cover = mk(1100)
  const overlap = `Read file src/big.ts, lines 80-1150\n` +
    Array.from({ length: 1071 }, (_, i) => `${80 + i}: const item_${79 + i} = compute(${79 + i}, "val");`).join("\n")
  const trimmed = trimOverlapRead(overlap, [cover], `bin/agent log read ${id} --kind record`)
  assert.ok(trimmed && trimmed.includes("80: const item_79") && trimmed.includes("1100: const item_1099") && trimmed.includes("1150: const item_1149"))

  // placeNotices fast path with empty anchors returns a fresh shallow copy without probing anchors.get().
  const msgs = [{ role: "user", content: "hi" }, { role: "assistant", content: "ok" }]
  let mapGets = 0
  const origGet = Map.prototype.get
  Map.prototype.get = function (this: Map<unknown, unknown>, key: unknown) {
    mapGets++
    return origGet.call(this, key)
  }
  let placed: typeof msgs
  try {
    placed = placeNotices(msgs, new Map())
  } finally {
    Map.prototype.get = origGet
  }
  assert.equal(mapGets, 0)
  assert.notEqual(placed, msgs)
  assert.deepEqual(placed, msgs)
})
