import assert from "node:assert/strict"
import { test } from "node:test"
import {
  FAILURE_STREAK_LIMIT,
  HAIKU_THRESHOLD,
  firstDelivery,
  THRESHOLD,
  buildStepMetric,
  contextOf,
  detectFailureStreak,
  detectStuck,
  extractReadKey,
  extractToolOutput,
  isExecTool,
  isMutatingTool,
  isToolFailure,
  nativeReadRange,
  setBounded,
  shouldCompact,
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
  assert.equal(send(tail,source,true),undefined)
  assert.equal(send(tail,source,false,""),undefined)
  assert.equal(send(tail,source.replace("2: value","3: value")),undefined)
  for (const change of [tail.replace("file.ts","other.ts"),tail.replace("8-80","8-79"),
    tail.replace("value 45  ","value 45 "),tail.replace("value 45","edited"),
    tail.replace("8-80","9-80"),tail+"\nextra",source])
    assert.equal(send(change,source),undefined)
  for (const warning of ["FAIL","error","log=abc","receipt"])
    assert.equal(send(tail.replace("value 45",warning),source.replace("value 45",warning)),undefined)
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

test("lowers compaction threshold for Haiku pricing cliff", () => {
  assert.equal(thresholdForModel("anthropic/claude-haiku-5-5"), HAIKU_THRESHOLD)
  assert.equal(thresholdForModel("claude-agent/haiku"), HAIKU_THRESHOLD)
  assert.equal(thresholdForModel("anthropic/claude-sonnet-5-6"), THRESHOLD)
  assert.equal(thresholdForModel(null), THRESHOLD)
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
