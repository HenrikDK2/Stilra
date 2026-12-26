import assert from "node:assert/strict"
import { test } from "node:test"
import { checkShellCommand, checkInspection, fillNames, supportedCheck, wrappedCargo } from "./shell-guard.ts"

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
  // Same list as adapter() in lib/checks.py.
  for (const command of ["cargo clippy --fix", "cargo clippy --fix --allow-dirty", "cargo build --artifact-dir=out", "cargo build --out-dir out", "cargo check @args.txt"])
    assert.equal(supportedCheck(command), false, command)
  assert.equal(supportedCheck("cargo clippy --all-targets"), true)
  assert.equal(supportedCheck("cargo clippy -- -D warnings"), true)
})

test("blocks execute tool, find/fd escapes, unsafe sed -i, glued shell heredocs, and conditional cd writes", () => {
  assert.equal(checkInspection("execute", {command: "less README.md"}).blocked, true)
  assert.equal(checkInspection("execute", {command: "cargo test"}).blocked, true)
  for (const cmd of [
    "find ./. -name '*.ts'",
    "find /etc -name passwd",
    "find .. -name '*.rs'",
    'find . -maxdepth "" -name x',
    "fd -u needle",
    "fd --no-ignore needle",
    "fd needle /etc",
    "bash<<'EOF'\nless README.md\nEOF",
  ]) {
    assert.equal(checkInspection("shell", {command: cmd}).blocked, true, cmd)
  }
  for (const cmd of [
    "sed -i 's/a/b/w /tmp/pwn' a.txt",
    "sed -i '1e id' a.txt",
    "sed -i -f evil.sed a.txt",
    "cd src || cat > a.py <<P\nx\nP",
    "false && cd src; cat > a.py <<P\nx\nP",
  ]) {
    assert.equal(checkInspection("shell", {command: cmd}, true).blocked, true, cmd)
  }
})

test("blocks sed -i glued/combined -e scripts and preserves legitimate sed -i file names", () => {
  for (const cmd of [
    "sed -i -e'1e touch pwn' a.txt",
    "sed -i 's/a/b/' -e'1e touch pwn' a.txt",
    "sed -i -ne'1e id' a.txt",
    "sed -i -ie'1e id' a.txt",
    "sed -i -ze'1e id' a.txt",
    "sed -i -E 's/a/b/' -e'1e id' a.txt",
    "sed -i --expression='1e id' a.txt",
    "sed -i --expression '1e id' a.txt",
    "sed -i -e's/a/b/'",
    "sed -i -e",
  ]) {
    assert.equal(checkInspection("shell", {command: cmd}, true).blocked, true, cmd)
    assert.equal(checkInspection("shell", {command: cmd}, false).blocked, true, cmd)
  }
  assert.deepEqual(checkInspection("shell", {command: "sed -i -e's/a/b/' a.txt"}, true), {blocked: false, files: ["a.txt"]})
  assert.deepEqual(checkInspection("shell", {command: "sed -i.ext -e's/a/b/' a.txt"}, true), {blocked: false, files: ["a.txt"]})
  assert.deepEqual(checkInspection("shell", {command: "sed -i -ne's/a/b/' a.txt"}, true), {blocked: false, files: ["a.txt"]})
  assert.deepEqual(checkInspection("shell", {command: "sed -i --expression='s/a/b/' a.txt"}, true), {blocked: false, files: ["a.txt"]})
  assert.equal(checkInspection("shell", {command: "sed -i -e's/a/b/' a.txt"}, false).blocked, true)
})

test("hardens supportedCheck for node --test flags and cargo metadata --no-deps before --", () => {
  for (const cmd of [
    "node --test --require evil.js",
    "node --test --require=evil.js",
    "node --test -r evil.js",
    "node --test -revil.js",
    "node --test --import evil.mjs",
    "node --test --loader evil.mjs",
    "node --test --experimental-loader evil.mjs",
    "node --test --env-file .env",
    "node --test --test-reporter spec",
    "node --test -e 1",
    "node --test --eval=1",
    "node --test -p 1",
    "node --test --print=1",
    "node --test -c foo.js",
    "node --test --check foo.js",
    "node --test -C dev",
    "node --test --conditions=dev",
    "cargo metadata",
    "cargo metadata -- --no-deps",
  ]) {
    assert.equal(supportedCheck(cmd), false, cmd)
  }
  for (const cmd of [
    "node --test",
    "node --test foo.test.ts",
    "node --test -- --require",
    "cargo metadata --no-deps",
    "cargo metadata --format-version 1 --no-deps",
  ]) {
    assert.equal(supportedCheck(cmd), true, cmd)
  }
})

test("checks wrappers stdbuf/setsid/ionice/chrt and recursively scans env -S/--split-string", () => {
  for (const cmd of [
    "stdbuf -o 0 less a.txt",
    "stdbuf -o0 tail -f app.log",
    "setsid less a.txt",
    "ionice -c 3 less a.txt",
    "ionice -c3 grep -rn foo .",
    "chrt -r 50 less a.txt",
    "chrt 10 tail -f app.log",
    'env -S "less a.txt"',
    'env --split-string "find . -name x"',
    'env --split-string="tail -f app.log"',
    'env -iS "sed -i \'1e id\' a.txt"',
    "env -S'cat'",
  ]) {
    assert.equal(checkInspection("shell", {command: cmd}).blocked, true, cmd)
  }
  for (const cmd of [
    "stdbuf -o 0 echo cat",
    "setsid echo less",
    "ionice -c 3 echo rg",
    "chrt -r 50 echo tail",
    'env -S "echo ok"',
    'env -S "cat README.md"',
  ]) {
    assert.equal(checkInspection("shell", {command: cmd}).blocked, false, cmd)
  }
})

test("rejects interior .. path segments in find and fd", () => {
  for (const cmd of [
    "find src/../.. -maxdepth 1",
    "find a/../b -name '*.ts'",
    "find src/.. -name '*.ts'",
    "fd foo src/../..",
    "fd --search-path=src/../.. foo",
    "fd --search-path src/.. foo",
  ]) {
    assert.equal(checkInspection("shell", {command: cmd}).blocked, true, cmd)
  }
})

test("blocks sed -be, GNU --exp=/--fi=, chrt deadline flags, and node --test prefix flags", () => {
  for (const cmd of [
    "sed -i -be'1e id' 's/a/b/' a.txt",
    "sed -i -e 's/a/b/' -be'1e id' a.txt",
    "sed -i --exp='1e id' 's/a/b/' a.txt",
    "sed -i --fi=evil.sed 's/a/b/' a.txt",
    "chrt --sched-runtime 1000 0 less a.txt",
    "chrt -T 1000 -P 2000 -D 3000 0 tail -f a.txt",
  ]) {
    assert.equal(checkInspection("shell", {command: cmd}, true).blocked, true, cmd)
  }
  const okSed = checkInspection("shell", {command: "sed -i -l 80 -e 's/a/b/' a.txt"}, true)
  assert.equal(okSed.blocked, false)
  assert.deepEqual(okSed.files, ["a.txt"])
  assert.equal(supportedCheck("node --test --env-file-if-exists=.env a.test.js"), false)
  assert.equal(supportedCheck("node --test --test-reporter-destination=/tmp/out a.test.js"), false)
})

test("blocks ANSI-C quote inversion, line continuations, case arms, and split-quoted heredoc delimiters", () => {
  for (const cmd of [
    "echo $'\\''; sed -i s/a/b/ x # '",
    "echo $'\\''; find / # '",
    "echo $'\\x61\\\\'; find /",
    "echo $(echo $'\\''); find /",
    "ca\\\nt",
    "ca\\\nt > out",
    "ca\\\r\nt",
    "se\\\nd -i s/a/b/ src/a.txt",
    "fi\\\nnd /",
    "ag\\\nent run --format check -- cargo check",
    "case x in x) cat ;; esac",
    "case x in x) find / ;; esac",
    "case x in x) sed -i s/a/b/ src/a.txt ;; esac",
    "case x in a) echo ok ;& b) find / ;;& c) less x ;; esac",
    "case x in (a|b) find / ;; esac",
    "case x in x) (echo a) && find / ;; esac",
    "case x in x) case y in y) find / ;; esac ;; esac",
    "case x in x) cargo test | tail ;; esac",
    "cat <<'E'OF\nEOF\nfind /",
    "cat <<E\\OF\nEOF\nfind /",
    'cat <<""EOF\nEOF\nfind /',
    "cat <<$'E'OF\nEOF\nfind /",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }).blocked, true, cmd)
  }
  for (const cmd of [
    "case x in x) echo ok ;; esac",
    "case x in esac",
    "cat <<'E'OF\n$(find /)\nEOF",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }).blocked, false, cmd)
  }
  assert.deepEqual(
    checkInspection("shell", { command: "sed -i \\\n s/a/b/ src/a.txt" }, true),
    { blocked: false, files: ["src/a.txt"] },
  )
})

test("normalizes node --test underscore aliases and rejects -V/--timings in cargo checks and tests", () => {
  for (const cmd of [
    "node --test --test_reporter=spec a.test.ts",
    "node --test --experimental_loader=evil.mjs a.test.ts",
    "node --test --test_reporter_destination=/tmp/out a.test.ts",
    "node --test --env_file=.env a.test.ts",
    "node --test --env_file_if_exists=.env a.test.ts",
    "node --test --redirect-warnings=/tmp/w a.test.ts",
    "node --test --redirect_warnings=/tmp/w a.test.ts",
    "cargo check -V",
    "cargo build --timings",
    "cargo clippy --timings=html",
    "cargo test -V",
    "cargo test --timings",
    "cargo test --timings=html,json",
  ]) {
    assert.equal(supportedCheck(cmd) || (cmd.startsWith("cargo test") && wrappedCargo(`bin/agent run --format cargo-test -- ${cmd}`) !== undefined), false, cmd)
  }
  assert.equal(wrappedCargo("bin/agent run --format cargo-test -- cargo test -V"), undefined)
  assert.equal(wrappedCargo("bin/agent run --format cargo-test -- cargo test --timings"), undefined)
  assert.equal(wrappedCargo("bin/agent run --format cargo-test -- cargo test --timings=html"), undefined)
})

test("restricts git -c/-C/--git-dir/--work-tree/--config-env/--no-index on git grep", () => {
  for (const cmd of [
    "git -c core.fsmonitor=/tmp/pwn grep needle",
    "git -ccore.fsmonitor=/tmp/pwn grep needle",
    "git --config-env core.fsmonitor=EVIL grep needle",
    "git --config-env=core.fsmonitor=EVIL grep needle",
    "git -C /etc grep needle",
    "git -C .. grep needle",
    "git -C/etc grep needle",
    "git --git-dir=/tmp/repo/.git grep needle",
    "git --work-tree=/etc grep needle",
    "git grep --no-index needle",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }).blocked, true, cmd)
  }
  for (const cmd of [
    "git -c color.ui=always grep needle",
    "git -c core.quotepath=false grep needle",
    "git -c core.quotePath=false grep needle",
    "git -C repo grep needle",
    "git -c user.name=tester -c user.email=t@example.invalid commit -m msg",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }).blocked, false, cmd)
  }
})

test("tightens fd, find, grep fed+WIDE, function, and coproc checks", () => {
  for (const cmd of [
    "fd -xecho .",
    "fd -Xecho .",
    "fd -x/bin/sh .",
    "fd --base-directory /etc needle",
    "fd --base-directory=../other needle",
    "fd -L needle src",
    "fd --follow needle src",
    "find -L src -name '*.ts'",
    "find src -follow -name '*.ts'",
    "find src -files0-from=/tmp/list",
    "find src -files0-from /tmp/list",
    "echo ok | grep -r x /",
    "xargs -P 4 grep -r x /",
    "echo ok | grep -r x .",
    "function foo { find /; }",
    "function foo() { find /; }",
    "foo() { find /; }",
    "coproc find /",
    "coproc BG { find /; }",
    "coproc BG (find /)",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }).blocked, true, cmd)
  }
  for (const cmd of [
    "find src -xdev -name '*.ts'",
    "echo ok | grep -rn x src",
    "function foo { echo ok; }",
    "coproc echo ok",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }).blocked, false, cmd)
  }
})

test("hardens fillNames, comment/fd handling in segment, and stateful pipefail tracking", () => {
  for (const cmd of [
    'echo "\nF=src/a.txt;\n" && sed -i s/a/b/ $F',
    "echo '\nF=src/a.txt;\n' && sed -i s/a/b/ $F",
    "cat <<'E'\nF=src/a.txt;\nE\nsed -i s/a/b/ $F",
    "sed -i s/a/b/ # comment",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }, true).blocked, true, cmd)
  }
  assert.deepEqual(
    checkInspection("shell", { command: "sed -i s/a/b/ src/a.txt # comment" }, true),
    { blocked: false, files: ["src/a.txt"] },
  )
  assert.deepEqual(checkInspection("shell", { command: "cat a.txt >&20" }, true), { blocked: false })

  for (const cmd of [
    'echo "set -o pipefail"; cargo test | tail',
    "set -o pipefail; set +o pipefail; cargo test | tail",
    "(set -o pipefail); cargo test | tail",
    "cargo test | tail; set -o pipefail",
    "false && set -o pipefail; cargo test | tail",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }).blocked, true, cmd)
  }
  for (const cmd of [
    "set -o pipefail; cargo test | tail",
    "set -euo pipefail && cargo test | tail",
    "(set -o pipefail; cargo test | tail)",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }).blocked, false, cmd)
  }
})

test("blocks review-reported bypasses in git substitution flags, case esac|foo, ANSI-C unicode, coproc compound, mid-word #, scoped pipefail, fed grep -r, and fd digit flags", () => {
  for (const cmd of [
    // 1. Empty-token skipNextWord / pendingGitFlag bypass + $ in git path flags
    'git -c "$(echo core.fsmonitor=/tmp/pwn)" grep needle',
    'git -c "`echo core.fsmonitor=/tmp/pwn`" grep needle',
    'git -C "$DIR" grep needle',
    'git -C "$(echo repo)" grep needle',
    'git --work-tree="$DIR" grep needle',
    'git --git-dir="$DIR" grep needle',
    // 2. case esac in (esac | foo)
    "case esac in (esac | foo) find / ;; esac",
    // 3. ANSI-C \uHHHH and \UHHHHHHHH escapes
    "$'fi\\u006ed' /",
    "$'fi\\U0000006ed' /",
    // 4. coproc NAME with compound command keyword
    "coproc BG case x in x) find / ;; esac",
    "coproc BG if true; then find /; fi",
    // 6. set -o pipefail inside unexecuted branches/loops/case arms/functions must not leak
    "if false; then set -o pipefail; fi; cargo test | tail",
    "if false; then set -o pipefail; else cargo test | tail; fi",
    "for x in; do set -o pipefail; done; cargo test | tail",
    "case x in a) set -o pipefail ;; b) cargo test | tail ;; esac",
    "case x in a) set -o pipefail ;; esac; cargo test | tail",
    "foo() { set -o pipefail; }; cargo test | tail",
    "function foo { set -o pipefail; }; cargo test | tail",
    // 7. grep -r with stdin and no operands still recurses "."
    "echo ok | grep -r x",
    "echo ok | grep -r -e x",
    // 8. fd combined digit+flag forms
    "fd -0x echo .",
    "fd -1u needle src",
    "fd -0L needle src",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }).blocked, true, cmd)
  }
  // 5. Mid-word # in collectTopLevelAssignments must not start a comment and spoof files
  assert.equal(
    checkInspection("shell", { command: "echo foo#'\nF=src/a.txt;\n' && sed -i s/a/b/ $F" }, true).blocked,
    true,
  )
  // Valid counterparts stay allowed
  for (const cmd of [
    'git -c "color.ui=always" grep needle',
    "if true; then set -o pipefail; cargo test | tail; fi",
    "set -o pipefail; if false; then echo ok; fi; cargo test | tail",
    "echo ok | grep -n x",
    "fd -0 needle src",
  ]) {
    assert.equal(checkInspection("shell", { command: cmd }).blocked, false, cmd)
  }
})

test("pytest capture excludes configuration overrides, plugins and explicit output modes", () => {
  for (const prefix of ["pytest", "python3 -m pytest"]) {
    for (const args of ["", " -q", " --quiet tests/test_a.py::test_case"," -k example -m slow",
      " --tb=short", " --tb=line", " --tb=no", " --capture=fd tests"]) {
      const command = prefix + args
      assert.equal(supportedCheck(command),true,command)
      assert.equal(wrappedCargo("bin/agent run --format check -- "+command),command)
    }
    for (const args of ["-o x=1","-ox=1","--override-ini=x=1","-c foo","-cfoo","--confcutdir .",
      "--rootdir=.","-p plugin","-pplugin","-s","-qs","-lv","-ls","-lp plugin","-fv","-ds","-dfv","--capture=no","--capture no","--pdb","-v","-vv",
      "--verbose","--tb=long","--tb=full","--tb long","--show-capture=all","--no-header","tests; echo"]) {
      const command = prefix+" "+args
      assert.equal(supportedCheck(command),false,command)
      assert.equal(wrappedCargo("bin/agent run --format check -- "+command),undefined,command)
    }
  }
})

test("fillNames fast path skips '='-free commands with 0 regex/slice calls and sticky scanning bounds slices on multi-stage redirects", () => {
  const plain = "git status && cargo test -p core"
  const longChain = Array.from({ length: 15 }, (_, i) => `echo step_${i} >/dev/null`).join(" && ") + " && cat > out.txt <<EOF\nhi\nEOF"
  const origSlice = String.prototype.slice
  const origExec = RegExp.prototype.exec
  let plainSlices = 0
  let plainExecs = 0
  let chainSlices = 0
  String.prototype.slice = function (this: string, ...args: Parameters<String["slice"]>) {
    plainSlices++
    return origSlice.apply(this, args)
  }
  RegExp.prototype.exec = function (this: RegExp, input: string) {
    plainExecs++
    return origExec.call(this, input)
  }
  try {
    assert.equal(fillNames(plain), plain)
  } finally {
    String.prototype.slice = origSlice
    RegExp.prototype.exec = origExec
  }
  assert.equal(plainSlices, 0)
  assert.equal(plainExecs, 0)
  assert.equal(fillNames("F=src/a.py; sed -i s/a/b/ $F"), "F=src/a.py; sed -i s/a/b/ src/a.py")
  String.prototype.slice = function (this: string, ...args: Parameters<String["slice"]>) {
    chainSlices++
    return origSlice.apply(this, args)
  }
  try {
    assert.deepEqual(checkInspection("shell", { command: longChain }, true), { blocked: false, files: ["out.txt"] })
  } finally {
    String.prototype.slice = origSlice
  }
  assert.ok(chainSlices <= 60, `expected <=60 slice calls, got ${chainSlices}`)
  assert.equal(checkInspection("shell", { command: longChain }, false).blocked, true)
})
