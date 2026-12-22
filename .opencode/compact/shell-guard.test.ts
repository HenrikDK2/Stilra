import assert from "node:assert/strict"
import { test } from "node:test"
import { checkShellCommand, checkInspection, supportedCheck, wrappedCargo } from "./shell-guard.ts"

test("runs read-only inspection that the output cap bounds", () => {
  for (const cmd of [
    "cat README.md", "sed -n '1,10p' file.txt", "sed -n '1,5p;9p' file", "head -n 20 foo.rs", "tail -n5 app.log",
    "git status | head -n 5", "ls -la; cat foo.txt", "true && sed 's/a/b/' x", "echo $(cat f)", "echo `tail -n 1 f`",
    "FOO=1 cat bar.txt", "/usr/bin/cat bar.txt", "env -u FOO cat file", "timeout -s KILL 5 head -n 1 file",
    "xargs -n 1 cat", "< file cat", "2>/dev/null cat file", "cat a >&2", "cat a 2>&1 | head", "git log\nhead -n 5 x",
    "python3 -m pytest tests | tail -20", "npm test 2>&1 | grep -i fail", "git status |\n grep branch",
    "grep -rn foo src", "grep foo f 2>/dev/null", "grep -n 'a > b' f", "rg foo", "git -C repo grep needle",
    "find src -name '*.py'", "find . -maxdepth 2 -type d", "git ls-files | xargs grep -n foo",
  ]) assert.equal(checkInspection("shell", {command: cmd}).blocked, false, `expected allowed: ${cmd}`)
})

test("refuses inspection that writes, starts commands, waits or walks ignored folders", () => {
  for (const [cmd, advice] of [
    ["cat > f <<EOF\nx\nEOF", "edit or write"], ["cat <<EOF >> f\nx\nEOF", "edit or write"],
    ["grep foo f > 2024.log", "edit or write"], ["cat a &> f", "edit or write"], ["echo $(cat f > g)", "edit or write"],
    ["sed -i s/a/b/ f", "edit or write"], ["sed -n -i 1p f", "edit or write"], ["git ls-files | xargs sed -i s/a/b/", "edit or write"],
    ["> out cat x", "bin/agent"], ["sudo cat /etc/shadow", "bin/agent"], ["sed 's/a/b/w out' f", "bin/agent"],
    ["sed '1e rm x' f", "bin/agent"], ["sed -f script f", "bin/agent"], ["tail -f app.log", "bin/agent"], ["less f", "bin/agent"],
    ["cat", "bin/agent"], ["grep foo", "bin/agent"], ["grep -rn foo", "bin/agent"], ["grep -rn foo .", "bin/agent"],
    ["rg --pre cat x", "bin/agent"], ["rg -uu x", "bin/agent"], ["git grep -Oless x", "bin/agent"],
    ["find . -name x", "git ls-files"], ["find src -name x -delete", "git ls-files"], ["find src -exec rm {} +", "git ls-files"],
    ["fd foo -x rm", "git ls-files"],
    ["cargo test 2>&1 | tail -5", "without a pipe"], ["timeout 5 cargo build |& tail", "without a pipe"],
    ["cd x && cargo clippy | grep warn", "without a pipe"],
  ]) {
    const result = checkInspection("shell", {command: cmd})
    assert.ok(result.blocked && result.reason.includes(advice), `${cmd}: ${JSON.stringify(result)}`)
  }
})

test("names the files that an editing role may write", () => {
  for (const [command, files] of [
    ["cat > a.py <<'P'\nfind(x)\ngrep = 1\nP\npython a.py", ["a.py"]], ["cat >> 'my file' <<P\nx\nP", ["my file"]],
    ["cat <<-P >out\n\thead\n\tP\ntrue", ["out"]], ["sed -i 's/(a)\\(b\\)/\\1/' a.py b.py", ["a.py", "b.py"]],
    ["cd src && cat > a.py <<P\nx\nP", ["src/a.py"]], ["cd /w/r; cd src\nsed -i s/a/b/ a.py /b.py", ["/w/r/src/a.py", "/b.py"]],
    ["sed -i.bak -e s/a/b/ f", ["f"]], ["grep foo f > log 2>/dev/null", ["log"]],
  ] as const) {
    assert.deepEqual(checkInspection("shell", {command}, true), {blocked: false, files: [...files]}, command)
    assert.equal(checkInspection("shell", {command}).blocked, true, command)
  }
  // The files cannot be named, or the command would still read without a limit.
  for (const command of ["cat > $f <<P\nx\nP", "sed -i s/a/b/ *.py", "git ls-files | xargs sed -i s/a/b/", "sed -i s/a/b/",
    "cd $x; cat > f <<P\nP", "(cd a; true); cat > f <<P\nP", "cd - && sed -i s/a/b/ f", "pushd a; sed -i s/a/b/ f",
    "x=$(cd a; pwd); cat > f <<P\nP", "true\n(cd a\ntrue)\nsed -i s/a/b/ f", "cat > out", "grep -rn foo . > out", "less f > out", "sudo sed -i s/a/b/ f", "> out cat x"])
    assert.equal(checkInspection("shell", {command}, true).blocked, true, command)
})

test("reads a heredoc as text unless a shell runs it", () => {
  for (const command of ["python - <<'P'\nless = more(1)\nfind . -name x\nP", "git commit -F - <<'E'\nless noise\ntail -f is refused\nE",
    "git commit -m \"$(cat <<'E'\nDon't use less\nfind . is slow\nE\n)\" && git status", "python3 <<'A' && node <<\\B\nless x\nA\nmore $(less y)\nB\necho ok", "cat <<<x", "cat <<P\n\\$(less f)\nP"])
    assert.equal(checkShellCommand(command).blocked, false, command)
  for (const command of ["bash <<'P'\nless f\nP", "cat <<'P' | sh\nless f\nP", "python - <<P\n$(less f)\nP", "python - <<P\n`less f`\nP",
    "python - <<'P'\nx\nP\nless f", "python - <<'P'; less f\nx\nP", "docker exec x bash <<'P'\nless f\nP"])
    assert.equal(checkShellCommand(command).blocked, true, command)
})

test("allows cat, sed, head, tail when used as arguments, commit messages, or test names", () => {
  const allowed = [
    'git commit -m "fix cat and head handling in shell guard"',
    "git commit -m 'replace sed/tail globs with token parser'",
    "cargo test test_head_and_tail_latency",
    "bin/agent find 'cat|sed|head|tail' .opencode/",
    "git rev-parse HEAD",
    "git diff --stat origin/main...HEAD",
    "echo 'do not run $(cat foo) in single quotes'",
    "bin/agent read src/cat.rs 1 40",
    "ls -la ./tail_dir/head_file",
    "nice -n 10 echo head",
    "env -u FOO echo cat",
    "< file printf tail",
    "2>/dev/null echo sed",
    "command -v cat",
    "command -V head",
  ]
  for (const cmd of allowed) {
    const res = checkShellCommand(cmd)
    assert.equal(res.blocked, false, `expected allowed: ${cmd}`)
  }
})

test("native search tools stay redirected; reviews, full reads and tests run", () => {
  for (const tool of ["grep","glob"]) assert.ok(checkInspection(tool, {}).blocked)
  assert.equal(checkInspection("read", {path:"AGENTS.md"}).blocked,false)
  for (const command of [
    "git show abcd1234:file", "git diff abcd1234..1234abcd", "bin/agent find grep",
    "npm test -- --grep name", "sh scripts/test.sh", "git log --grep=foo", "command -v rg",
  ]) assert.equal(checkInspection("bash", {command}).blocked,false,command)
})

test("absolute timeout keeps inspection and runner checks in command position", () => {
  const literal = "bin/agent run --format cargo-test -- cargo test --bins"
  assert.equal(wrappedCargo(literal), "cargo test --bins")
  for (const prefix of ["/usr/bin/timeout 5", "/usr/bin/timeout -s TERM -- 5s"]) {
    const command = `${prefix} ${literal}`
    assert.equal(wrappedCargo(command), undefined)
    const runner = checkInspection("shell", {command})
    assert.ok(runner.blocked && runner.command === "agent run", command)
    assert.ok(checkInspection("bash", {command: `${prefix} less needle`}).blocked)
    assert.equal(checkShellCommand(`${prefix} echo rg`).blocked, false)
  }
})

test("sed scripts that write or run something are refused, plain ones run", () => {
  const run = (script: string) => checkShellCommand(`sed -n '${script}' a.py`)
  for (const script of ["1,5p", "/def x/,+12p", "/a|b(c)/,/^$/p", "/a\\/b/,$p", "3,/end/d", "s/a\\/b/c/g", "s|a/b|c|", "1p;9p", "$p", "p"])
    assert.equal(run(script).blocked, false, script)
  for (const script of ["s/a/b/w /tmp/g", "s/a/b/w /tmp/x/g", "s/a/b/e", "/a/w out", "1e date", "/a/,/b/w /c/p", "s/a/b/;w out", "1r x", "/a/s/b/c/w d/g", "s/a/b/gw x", "/x/e;p"])
    assert.equal(run(script).blocked, true, script)
})

test("follows a path the command sets once", () => {
  const files = (command: string) => { const r = checkShellCommand(command, true); return r.blocked ? null : r.files ?? [] }
  assert.deepEqual(files("F=/tmp/a.py\nsed -i 's/$F/b/' $F; cat > \"${F}\" <<'E'\nx\nE"), ["/tmp/a.py", "/tmp/a.py"])
  assert.deepEqual(files("D=src/lib && cd $D && cat a > $D/b.py"), ["src/lib/src/lib/b.py"])
  // Set twice, changed, computed, expanded otherwise, or not set by this command alone.
  for (const command of ["F=a; F=b; sed -i s/a/b/ $F", "F=a; for F in b; do sed -i s/a/b/ $F; done", "F=a; read F; sed -i s/a/b/ $F",
    "F=a; F+=b; sed -i s/a/b/ $F", "F=a; sed -i s/a/b/ ${F%a}", "F=$(date); sed -i s/a/b/ $F", "F=a* ; sed -i s/a/b/ $F",
    "F=a cat x; sed -i s/a/b/ $F", "(F=a); sed -i s/a/b/ $F", "sed -i s/a/b/ $F", "F=a | cat; sed -i s/a/b/ $F", "F=a; sed -i s/a/b/ '$F'", "F=a; sed -i s/a/b/ $FF"])
    assert.equal(files(command), null, command)
  assert.equal(checkShellCommand("F=a.py; sed -i s/a/b/ $F").blocked, true)
})

test("says when bin/agent run is the wrong tool", () => {
  const why = (command: string) => { const r = checkShellCommand(command, true); return r.blocked ? r.reason : "" }
  for (const command of ["bin/agent run -- python -m pytest -q", "bin/agent run --help", "bin/agent run python x.py | tail -3"])
    assert.match(why(command), /Run this command directly/, command)
  for (const command of ["bin/agent run --format cargo-test -- cargo test", "bin/agent run", "bin/agent 'run' x"]) assert.match(why(command), /Runner only/, command)
})

test("cargo forms that write elsewhere are not checks", () => {
  // Same list as adapter() in bin/retrieval/checks.py.
  for (const command of ["cargo clippy --fix", "cargo clippy --fix --allow-dirty", "cargo build --artifact-dir=out", "cargo build --out-dir out"])
    assert.equal(supportedCheck(command), false, command)
  assert.equal(supportedCheck("cargo clippy --all-targets"), true)
})
