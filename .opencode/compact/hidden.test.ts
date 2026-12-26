import assert from "node:assert/strict"
import { mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import path from "node:path"
import test from "node:test"
import { execFileSync } from "node:child_process"
import { readFileSync } from "node:fs"
import { firstDelivery } from "./logic.ts"
import { compactUnifiedDiff, hiddenLines, hiddenNote, wholeDiff } from "./hidden.ts"

const rows = (n: number, odd: Record<number,string> = {}) =>
  Array.from({length:n},(_,i)=>odd[i+1] ?? `case ${i+1} want=${i} got=${i} state=ok`)
// The host shows the start and the end of a long result around a marker of its own.
const cut = (lines: string[]) => [...lines.slice(0,50),"...","",...lines.slice(-50)].join("\n")

test("names the hidden line that differs", () => {
  const lines = rows(1400,{731:"case 731 want=9 got=11 state=MISMATCH"})
  assert.equal(hiddenLines(lines.join("\n")+"\n",cut(lines)),
    "[hidden lines 51-1350: all alike except]\n731: case 731 want=9 got=11 state=MISMATCH")
})

test("says nothing without an exception, or when it is already visible", () => {
  assert.equal(hiddenLines(rows(1400).join("\n"),cut(rows(1400))),"")
  const lines = rows(1400,{3:"odd one"})
  assert.equal(hiddenLines(lines.join("\n"),cut(lines)),"")
})

test("irregular text gets failures only, and only after a failed command", () => {
  const word = (i: number) => String.fromCharCode(97+i%26,97+Math.floor(i/26)%26)
  const lines = Array.from({length:600},(_,i)=>`${word(i)} text ${word(i*7)}`)
  lines[299] = "E   TypeError: boom"
  lines[300] = "error: it broke"
  assert.equal(hiddenLines(lines.join("\n"),cut(lines),0),"")
  assert.equal(hiddenLines(lines.join("\n"),cut(lines),1),"[hidden lines 51-550: failures]\n300: E   TypeError: boom\n301: error: it broke")
})

test("the note stays small", () => {
  const odd = Object.fromEntries(Array.from({length:8},(_,i)=>[100+i*50,`${"xyzwvuts"[i]}`.repeat(5000)]))
  const lines = rows(1400,odd)
  assert.ok(hiddenLines(lines.join("\n"),cut(lines)).length < 1500)
})

test("reads only the file the host saved for a cut result", () => {
  const dir = mkdtempSync(path.join(tmpdir(),"hidden-"))
  try {
    const file = path.join(dir,"out")
    const lines = rows(1400,{731:"odd"})
    writeFileSync(file,lines.join("\n"))
    const result = (truncated: boolean, fullOutputPath: unknown) => ({output:{fullOutputPath},metadata:{exit:0,truncated}})
    assert.match(hiddenNote(result(true,file),cut(lines)),/731: odd$/)
    // A failed command: the host adds its exit status as a second part.
    const visible = rows(1400,{1399:"error: at the end, in sight"})
    writeFileSync(file,visible.join("\n")+"\n")
    const failed = {...result(true,file),metadata:{exit:101,truncated:true},content:[{text:cut(visible)+"\n"},{text:"Exit code: 101"}]}
    assert.equal(hiddenNote(failed,cut(visible)+"\n\nExit code: 101"),"")
    for (const value of [result(false,file),result(true,dir),result(true,path.join(dir,"gone")),result(true,7),undefined])
      assert.equal(hiddenNote(value,cut(lines)),"")
  } finally {
    rmSync(dir,{recursive:true})
  }
})

test("a diff of up to 20,000 bytes comes whole", () => {
  const folder = mkdtempSync(path.join(tmpdir(),"hidden-"))
  try {
    const file = path.join(folder,"out")
    const lines = Array.from({length:400},(_,i)=>`+ changed line ${i}`)
    const text = lines.join("\n")
    writeFileSync(file,text)
    const result = {output:{exitCode:1,fullOutputPath:file,output:cut(lines)},metadata:{exit:1,truncated:true},
      content:[{type:"text",text:cut(lines)},{type:"text",text:"Exit code: 1"}]}
    for (const command of ["git show HEAD","git -C x -c a=b diff --stat","git --no-pager diff HEAD",
      "seq 100000 101500 > src/n.txt; git add -N src/n.txt; git diff src/n.txt",
      "cat a; git -C x -c a=b diff --stat; git diff", "cd x && git show HEAD"]) {
      const whole = wholeDiff(command,result)
      assert.equal(whole?.content?.[0]?.text,text,command)
      assert.deepEqual(whole?.content?.[1],{type:"text",text:"Exit code: 1"})
      assert.deepEqual([whole?.output,whole?.metadata],[{exitCode:1,output:text},{exit:1,truncated:false}])
      assert.equal(hiddenNote(whole,text),"")
    }
    assert.equal(result.metadata.truncated,true)
    for (const command of [
      "cat big.log","echo git show","git log -p","git status; ./git-diff-tool",
      "echo ok; git diff > out", "echo ok; git show HEAD:file", "echo ok | head; git diff",
      "(cd x); git diff", "echo $(pwd); git diff", "echo a || git diff", "echo ok; git diff < file",
      "cd x && git diff HEAD | grep -v '^ '",
      "git diff --quiet; echo SECRET",
      "git show --stat HEAD && ls -laR",
      'echo "ok\ngit diff"',
      "git diff\necho SECRET",
      'git diff "$(cat /etc/passwd)"',
      undefined,
    ]) assert.equal(wholeDiff(command,result),undefined,String(command))
    assert.equal(wholeDiff("git diff",{...result,metadata:{truncated:false}}),undefined)
    assert.equal(wholeDiff("git diff",{...result,output:{fullOutputPath:path.join(folder,"gone")}}),undefined)
    assert.equal(wholeDiff("git diff",undefined),undefined)
    writeFileSync(file,"+".repeat(20000))
    assert.equal(wholeDiff("git show --stat -p HEAD",result)?.content?.[0]?.text,"+".repeat(20000))
    writeFileSync(file,"+".repeat(20001))
    assert.equal(wholeDiff("git diff",result),undefined)
  } finally {
    rmSync(folder,{recursive:true})
  }
})

test("excludes git show REV:path from wholeDiff and summarizes diffs larger than 20KB", () => {
  const folder = mkdtempSync(path.join(tmpdir(), "hidden-diff-"))
  try {
    const file = path.join(folder, "out")
    const small = "export const x = 1\n".repeat(300)
    writeFileSync(file, small)
    const smallResult = {
      output: { fullOutputPath: file },
      metadata: { exit: 0, truncated: true },
      content: [{ type: "text", text: small.slice(0, 100) }],
    }
    for (const command of [
      "git show HEAD:src/a.ts",
      "git show abc1234:file.py",
      "git show :0:file.txt",
      "git -C repo show origin/main:README.md",
    ]) {
      assert.equal(wholeDiff(command, smallResult), undefined, command)
    }

    const hugeDiff = [
      "diff --git a/src/a.ts b/src/a.ts",
      "--- a/src/a.ts",
      "+++ b/src/a.ts",
      "@@ -1,2 +1,4 @@",
      "-const old = 1",
      "+const next = 1",
      "+// " + "a".repeat(12000),
      "+// " + "b".repeat(12000),
      "diff --git a/src/b.ts b/src/b.ts",
      "--- a/src/b.ts",
      "+++ b/src/b.ts",
      "@@ -1,2 +1,1 @@",
      "-removed 1",
      "-removed 2",
      "+added 1",
      "+++ added literal",
      "--- removed literal",
    ].join("\n")
    writeFileSync(file, hugeDiff)
    const bigResult = {
      output: { fullOutputPath: file },
      metadata: { exit: 0, truncated: true },
      content: [{ type: "text", text: "truncated" }],
    }
    assert.equal(wholeDiff("git diff", bigResult), undefined)
    const note = hiddenNote(bigResult, "truncated", "git diff")
    assert.match(note, /\[diff summary: 2 files, \+5 -4 \(exceeded 20000B full diff cap\)\]/)
    assert.equal(hiddenNote(bigResult, "truncated", "echo ok > file; git show HEAD"), note)
    assert.match(note, /src\/a\.ts \+3 -1/)
    assert.match(note, /src\/b\.ts \+2 -3/)
    assert.equal(hiddenNote(bigResult, "truncated", "git show HEAD:src/a.ts"), "")
  } finally {
    rmSync(folder, { recursive: true })
  }
})

test("refuses symlinked fullOutputPath in both wholeDiff and hiddenNote", () => {
  const folder = mkdtempSync(path.join(tmpdir(), "hidden-sym-"))
  try {
    const target = path.join(folder, "target")
    const link = path.join(folder, "link")
    const lines = rows(1400, { 731: "odd" })
    writeFileSync(target, lines.join("\n"))
    symlinkSync(target, link)
    const result = {
      output: { fullOutputPath: link },
      metadata: { exit: 0, truncated: true },
      content: [{ type: "text", text: cut(lines) }],
    }
    assert.equal(wholeDiff("git diff", result), undefined)
    assert.equal(hiddenNote(result, cut(lines), "git diff"), "")
    assert.equal(hiddenNote(result, cut(lines)), "")
  } finally {
    rmSync(folder, { recursive: true })
  }
})

test("compact hunks apply with Git across split changes, literal headers and missing final newline", t => {
  const cwd = mkdtempSync(path.join(tmpdir(), "hidden-apply-"))
  t.after(() => rmSync(cwd,{recursive:true}))
  const git = (...args:string[]) => execFileSync("git",args,{cwd,encoding:"utf8"})
  git("init","-q")
  const file = path.join(cwd,"example")
  const before = rows(100).map(row => row+"é".repeat(90))
  before[10] = "-- removed literal"
  const original = before.join("\n")
  writeFileSync(file,original)
  git("add","example")
  const after = [...before]
  after.splice(10,1,"++ added literal","extra addition")
  after.splice(17,2)
  after.splice(43,0,"added")
  after.splice(48,1,"edited")
  after[after.length-1] = "last line"
  const changed = after.join("\n")
  writeFileSync(file,changed)
  const raw = git("diff","--no-color")
  const compact = compactUnifiedDiff(raw,"read full")
  assert.ok(compact?.endsWith("\n[diff context trimmed to -U1; full: read full]"))
  const patch = compact!.slice(0,compact!.lastIndexOf("\n[diff context"))
  assert.ok(patch.split("@@ -").length > raw.split("@@ -").length)
  const evidence = (text:string) => text.split("\n").filter(line => /^(?:[-+\\]|diff --git)/.test(line))
  assert.deepEqual(evidence(patch), evidence(raw))
  writeFileSync(file,original)
  execFileSync("git",["apply","-"],{cwd,input:patch})
  assert.equal(readFileSync(file,"utf8"),changed)
  const trailing = "@@ -101,4 +101,4 @@\n-old\n+new\n one\n two\n three\n\\ No newline at end of file\n"
  assert.ok(compactUnifiedDiff(raw+trailing,"full")?.includes(trailing))
  const deliver = (command:string,exit=0) => firstDelivery("shell",command,
    {content:[{type:"text",text:raw}],metadata:{exit,truncated:false}},raw,"a".repeat(32))
  assert.match(deliver("git show HEAD")!,/full: bin\/agent log read/)
  assert.match(deliver("git diff")!,/trimmed to -U1/)
  assert.equal(deliver("git diff",1),undefined)
  for (const opt of ["-U3","-U 5","--unified=3","--stat","--name-only","--check","| cat","> log","&& echo"])
    assert.equal(deliver("git diff "+opt),undefined,opt)
  for (const malformed of [raw.replace("@@ -","@@ -999999999999999999"),raw.replace("@@ -","@@@ -"),raw.slice(0,-100)])
    assert.equal(compactUnifiedDiff(malformed,"full"),undefined)
})

test("a truncated diff that fits only after trimming retains mode, rename and all edits", t => {
  const cwd = mkdtempSync(path.join(tmpdir(),"hidden-limit-"))
  t.after(() => rmSync(cwd,{recursive:true}))
  const file = path.join(cwd,"out")
  const context = " " + "é".repeat(1900) + "\n"
  const meta = "diff --git a/a b/b\nold mode 100644\nnew mode 100755\nrename from a\nrename to b\n--- a/a\n+++ b/b\n"
  const raw = meta+"@@ -10,7 +30,7 @@ func\n"+context.repeat(3)+"-before\n+after\n"+context.repeat(3)
  writeFileSync(file,raw)
  const result = {output:{fullOutputPath:file},metadata:{exit:0,truncated:true},content:[{text:"cut"}]}
  const restored = wholeDiff("echo ready && git diff",result)
  assert.equal(restored?.content?.[0]?.text, meta+"@@ -12,3 +32,3 @@ func\n"+context+"-before\n+after\n"+context+
    `\n[diff context trimmed to -U1; full: ${file}]`)
  assert.equal(wholeDiff("git diff --unified=3",result),undefined)
  assert.equal(wholeDiff("git diff",{...result,metadata:{exit:1,truncated:true}}),undefined)
})

test("hiddenLines preserves float/unicode-whitespace parity, skips blank-line shaping, and bounds replace work", () => {
  // Floats with >=7 fractional digits shape identically to baseline (#.#), distinct from short floats (#).
  const floatLines = Array.from({ length: 200 }, (_, i) => `ts=${1 + (i % 9)}.${(1234567 + i).toString()} ok`)
  floatLines[100] = "ts=1.23 ok"
  assert.equal(
    hiddenLines(floatLines.join("\n"), cut(floatLines), 0),
    "[hidden lines 51-150: all alike except]\n101: ts=1.23 ok",
  )
  // Unicode whitespace (\u00a0, \u2000, \u3000) normalizes to a single ASCII space, matching regular rows.
  const wsLines = Array.from({ length: 200 }, (_, i) =>
    i % 3 === 0 ? `col\u2000val=${i}` : i % 3 === 1 ? `col\u3000val=${i}` : `col\u00a0val=${i}`,
  )
  wsLines[100] = "col val=999 BROKEN"
  assert.equal(
    hiddenLines(wsLines.join("\n"), cut(wsLines), 0),
    "[hidden lines 51-150: all alike except]\n101: col val=999 BROKEN",
  )
  // Blank-heavy input skips shaping blank lines and avoids redundant whitespace regex passes (fails on baseline).
  const blankHeavy = Array.from({ length: 200 }, (_, i) => (i % 4 === 0 ? `row val=${i} status=ok` : "   "))
  let replaceCalls = 0
  const origReplace = String.prototype.replace
  String.prototype.replace = function (this: string, ...args: Parameters<String["replace"]>) {
    replaceCalls++
    return origReplace.apply(this, args as never)
  }
  try {
    assert.equal(hiddenLines(blankHeavy.join("\n"), cut(blankHeavy), 0), "")
  } finally {
    String.prototype.replace = origReplace
  }
  assert.ok(replaceCalls <= 150, `expected <=150 replace calls, got ${replaceCalls}`)
  const manyRare = Array.from({ length: 200 }, (_, i) =>
    `unique_line_${String.fromCharCode(65 + (i % 26), 65 + (Math.floor(i / 26) % 26))}`,
  )
  manyRare[100] = "ERROR: failure inside irregular output"
  assert.equal(hiddenLines(manyRare.join("\n"), cut(manyRare), 0), "")
  assert.equal(
    hiddenLines(manyRare.join("\n"), cut(manyRare), 1),
    "[hidden lines 51-150: failures]\n101: ERROR: failure inside irregular output",
  )
})
