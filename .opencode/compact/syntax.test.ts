import assert from "node:assert/strict"
import { mkdtemp, readdir, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import path from "node:path"
import { test } from "node:test"
import { editedFiles, newErrors, shellEdits, snapshot, syntaxError } from "./syntax.ts"

test("names the line of a new syntax error and never runs the file", async () => {
  const root = await mkdtemp(path.join(tmpdir(), "syntax-"))
  try {
    const change = async (file: string, old: string | null, text: string) => {
      if (old !== null) await writeFile(path.join(root, file), old)
      const before = await snapshot(root, [file])
      await writeFile(path.join(root, file), text)
      return newErrors(root, before)
    }
    assert.match(await change("a.py", "x = 1\n", "x = 1\ny = (2\n"), /^new syntax error: a\.py:2 '\(' was never closed$/)
    assert.equal(await change("a.py", "y = (2\n", "y = (3\n"), "", "already broken")
    assert.equal(await change("a.py", "x = 1\n", "import os; os.mkdir('ran')\n"), "")
    assert.match(await change("new.py", null, "def f(:\n"), /^new syntax error: new\.py:1 /)
    assert.match(await change("run", "#!/bin/sh\ntrue\n", "#!/bin/sh\nmkdir ran\nif true; then\n"), /^new syntax error: run:\d+ .*(unexpected|end of file)/i)
    assert.match(await change("b.sh", null, "mkdir ran\nfi\n"), /^new syntax error: b\.sh:2 .*fi/)
    assert.equal(await change("b.sh", null, "mkdir ran\n[[ a == b ]] && x=(1 2)\n"), "")
    assert.equal(await change("tool", "#!/usr/bin/env python3\n", "#!/usr/bin/env python3\nx = 1\n"), "")
    assert.match(await change("tool", "#!/usr/bin/env python3\n", "#!/usr/bin/env python3\nx = \n"), /tool:2 /)
    assert.equal(await change("notes.md", "a", "if ("), "")
    assert.equal(await change("same.py", "x = (\n", "x = (\n"), "")
    assert.equal(await change("big.py", null, "(" + " ".repeat(600 * 1024)), "", "over the size limit")
    assert.ok(!(await readdir(root)).includes("ran"))
    const gone = await snapshot(root, ["missing.py"])
    assert.equal(await newErrors(root, gone), "")
  } finally { await rm(root, { recursive: true }) }
})

test("reports JavaScript errors only where the host's parser exists", async () => {
  const host = globalThis as any
  assert.equal(await syntaxError("a.ts", "foo("), host.Bun ? "1 Unexpected end of file" : null)
  if (host.Bun) return
  class Transpiler {
    loader: string
    constructor(options: { loader: string }) { this.loader = options.loader }
    scan(text: string) { if (text.includes("(")) throw Object.assign(new Error("bad " + this.loader), { position: { line: 3 } }) }
  }
  try {
    host.Bun = { Transpiler }
    assert.equal(await syntaxError("a.mts", "foo("), "3 bad ts")
    assert.equal(await syntaxError("a.js", "foo("), "3 bad jsx")
    assert.equal(await syntaxError("a.ts", "foo"), null)
  } finally { delete host.Bun }
})

test("finds the files each editing tool names", () => {
  assert.deepEqual(editedFiles("edit", { path: "a.py" }), ["a.py"])
  assert.deepEqual(editedFiles("patch", { patchText: "*** Begin Patch\n*** Update File: a.py\n*** Move to: b.py\n@@\n-x\n+*** Add File: no\n*** Add File: c.ts\n+x\n*** Delete File: d.py\n*** End Patch" }), ["a.py", "b.py", "c.ts"])
  assert.deepEqual(editedFiles("shell", { command: "x" }), [])
  assert.deepEqual(editedFiles("edit", undefined), [])
})

test("finds the source files a shell edit names", () => {
  assert.deepEqual(shellEdits("cat >> tests/a.py <<'P'\nx\nP"), ["tests/a.py"])
  assert.deepEqual(shellEdits("python - <<'P'\np = Path('src/a.py'); p.write_text(p.read_text())\nP"), ["src/a.py"])
  assert.deepEqual(shellEdits("sed -i s/a/b/ a.ts ./b.sh a.ts"), ["a.ts", "./b.sh"])
  for (const command of ["grep -n x a.py 2>&1 | head", "python a.py 2>/dev/null", "python -m pytest a.py > /dev/null", undefined, "sed -n 1,5p a.py"])
    assert.deepEqual(shellEdits(command), [], String(command))
})
