import assert from "node:assert/strict"
import { mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import path from "node:path"
import test from "node:test"
import { hiddenLines, hiddenNote } from "./hidden.ts"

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
    for (const value of [result(false,file),result(true,dir),result(true,path.join(dir,"gone")),result(true,7),undefined])
      assert.equal(hiddenNote(value,cut(lines)),"")
  } finally {
    rmSync(dir,{recursive:true})
  }
})
