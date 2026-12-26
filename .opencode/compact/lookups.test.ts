import { strict as assert } from "node:assert"
import { spawn, spawnSync } from "node:child_process"
import { existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import path from "node:path"
import { fileURLToPath } from "node:url"
import { after, test } from "node:test"
import { agentRuns, lookupNote, rewriteLookups, suggestLookups } from "./lookups.ts"
import { checkInspection } from "./shell-guard.ts"

const agent = fileURLToPath(new URL("../../bin/agent", import.meta.url))
const temp = mkdtempSync(path.join(tmpdir(), "lookups-"))
const root = path.join(temp, "project")
after(() => rmSync(temp, {recursive: true, force: true}))

const put = (name: string, text: string) => {
  mkdirSync(path.dirname(path.join(root, name)), {recursive: true})
  writeFileSync(path.join(root, name), text)
}
const sh = (command: string, cwd = root) => spawnSync("bash", ["-c", command], {cwd, encoding: "utf8"})
/** As sh, without blocking: the fixture is only read, so commands can run side by side. */
const later = (command: string) => new Promise<{stdout: string, stderr: string, status: number | null}>((done, fail) => {
  const child = spawn("bash", ["-c", command], {cwd: root, stdio: ["ignore", "pipe", "pipe"]})
  let stdout = "", stderr = ""
  child.stdout.setEncoding("utf8").on("data", chunk => stdout += chunk)
  child.stderr.setEncoding("utf8").on("data", chunk => stderr += chunk)
  child.on("error", fail).on("close", status => done({stdout, stderr, status}))
})
const git = (args: string) => assert.equal(sh(`git -c user.name=t -c user.email=t@example.invalid ${args}`).status, 0)

mkdirSync(root, {recursive: true})
git("init -q")
put("src/a.txt", "alpha one\nbeta two\ngamma $HOME three\n-dash line\nback\\slash\n\"quoted\" 'text'\n")
put("src/with space.txt", "beta in a spaced name\n")
put("src/-lead.txt", "beta behind a dash\n")
put("src/long.txt", Array.from({length: 900}, (_, i) => `line ${i + 1}`).join("\n") + "\n")
put("empty.txt", "")
put("open.txt", "no newline")
put("data.bin", "beta\0gamma\n")
put("out/ignored.log", "beta ignored\n")
put(".gitignore", "out/\n")
git("add -A")
git("commit -qm first")
put("src/new.txt", "beta untracked\n")
git(`worktree add -q ${path.join(temp, "linked")}`)
symlinkSync(path.join(temp, "linked"), path.join(root, "link"))
writeFileSync(path.join(temp, "elsewhere.txt"), "beta outside\n")

const where = {root, agent}
const rewrite = (command: string) => rewriteLookups(command, where)
/** What a reader printed, without the file names and line numbers that "read" adds. */
const bare = (text: string) => text.split("\n").filter(line => line && !/^@ |^==> .* <==$/.test(line)).map(line => line.replace(/^\s*\d+(?::\s|\t)/, "")).join("\n")

const searches = [
  "grep -n beta src/a.txt", "grep -rn beta src", "grep -rn beta .", "grep -c beta src/a.txt", "grep -v beta src/a.txt",
  "grep -o 'bet.' src/a.txt", "grep -w two src/a.txt", "grep -L beta src/a.txt src/long.txt", "grep -e alpha -e gamma src/a.txt",
  "grep -rn --include='*.txt' beta .", "grep -n 'gamma $HOME' src/a.txt", "grep -n \"gamma \\$HOME\" src/a.txt", "grep -F 'back\\slash' src/a.txt",
  "grep -n -- -dash src/a.txt", "grep -n -e -dash src/a.txt", "grep -n \"\\\"quoted\\\" 'text'\" src/a.txt", "grep -n beta 'src/with space.txt'",
  "grep -n beta -- src/-lead.txt", "grep -E 'alpha|beta' src/a.txt", "grep 'alpha\\|beta' src/a.txt", "egrep 'al(ph)+a' src/a.txt",
  "grep -n beta src/a.txt src/none.txt", "grep -n absent src/a.txt", "grep -n beta data.bin", "grep -n beta empty.txt", "grep -rn beta out",
  "grep -rn beta link/src", "rg --no-ignore -n beta out/", "rg --files src", "rg -n beta src", "rg beta src/a.txt", "rg -n -g '*.txt' beta src", "git grep -n beta", "git grep -n beta -- src",
  "git -C src grep -n beta", "find . -name '*.txt' -not -path './link/*'", "find src -type f -name 'a*'",
  "grep -rn beta src | wc -l", "grep -n beta src/a.txt | head -1", "cd src && grep -n beta a.txt", "cd src; grep -rn beta . | head -3",
  "grep -n absent src/a.txt || echo none", "F=src/a.txt; grep -n beta $F", "for f in src/a.txt src/new.txt; do grep -n beta \"$f\"; done",
  "grep -n beta src/a.txt 2>&1 && echo yes", "LC_ALL=C grep -n beta src/a.txt", "timeout 5 grep -n beta src/a.txt",
]

const runPool = async <T>(items: readonly T[], limit: number, fn: (item: T) => Promise<void>): Promise<void> => {
  let next = 0
  await Promise.all(Array.from({length: Math.min(limit, items.length)}, async () => {
    while (next < items.length) await fn(items[next++]!)
  }))
}

test("a rewritten search prints and reports what the command written did", async () => {
  await runPool(searches, 6, async command => {
    const plan = rewrite(command)
    assert.equal(plan.rewritten, 1, command)
    const [old, now] = await Promise.all([later(command), later(plan.command)])
    const sorted = (text: string) => command.startsWith("rg") || command.startsWith("find") ? text.split("\n").sort().join("\n") : text
    assert.equal(sorted(now.stdout), sorted(old.stdout), plan.command)
    assert.equal(now.status, old.status, plan.command)
    assert.equal(now.stderr, old.stderr, plan.command)
  })
})

const reads = [
  "cat src/a.txt", "cat src/a.txt src/new.txt", "cat 'src/with space.txt'", "cat -- src/-lead.txt", "cat open.txt", "cat empty.txt", "cat data.bin",
  "cat src/none.txt", "cat src/a.txt src/none.txt", "cat -n src/a.txt", "cat -A src/a.txt", "cat out/ignored.log", "cat link/src/a.txt",
  "head src/long.txt", "head -3 src/long.txt", "head -n 3 src/long.txt", "head -c 7 src/a.txt", "head -n -2 src/a.txt", "tail -2 src/long.txt",
  "tail -n +898 src/long.txt", "tail -n 2 src/a.txt src/new.txt", "sed -n 2,4p src/a.txt", "sed -n '1p;3p' src/a.txt", "sed -n '5,9p' src/a.txt",
  "sed -n '$p' src/a.txt", "sed -n '2,$p' src/a.txt", "sed -n '3,4p;1p' src/a.txt", "sed -n -e 2p src/a.txt",
  "nl -ba src/a.txt", "cat src/a.txt | head -2", "cat src/a.txt | tail -2", "cat src/long.txt | sed -n '10,12p'", "nl -ba src/a.txt | sed -n 2,3p",
  "cat src/long.txt | awk 'NR>=10 && NR<=12'", "cat src/long.txt | awk 'NR<4'", "sed -n 1,30p src/long.txt | head -4",
  "cd src && cat a.txt", "cat src/none.txt || echo missing", "for f in src/a.txt src/new.txt; do cat $f; done",
]

test("a rewritten read prints the same lines and reports the same status", async () => {
  await runPool(reads, 6, async command => {
    const plan = rewrite(command)
    assert.ok(plan.rewritten >= 1, command)
    const [old, now] = await Promise.all([later(command), later(plan.command)])
    assert.equal(bare(now.stdout), bare(old.stdout), plan.command)
    assert.equal(now.status, old.status, plan.command)
  })
})

test("a range past the end succeeds, as sed does, and says why nothing came", () => {
  const now = sh(rewrite("sed -n '90,99p' src/a.txt").command)
  assert.deepEqual([now.status, now.stdout.trim()], [0, "agent: src/a.txt has 6 line(s) (requested 90-99)"])
})

test("a search into a file-content pipe keeps the same answer", () => {
  for (const command of ["cat src/a.txt | grep -n beta", "cat src/a.txt | grep -c beta", "cat src/a.txt | grep -e alpha -e beta", "cat src/a.txt | rg beta"]) {
    const plan = rewrite(command)
    assert.match(plan.command, / find --as=/, command)
    const [old, now] = [sh(command), sh(plan.command)]
    assert.equal(now.stdout, old.stdout, plan.command)
    assert.equal(now.status, old.status, plan.command)
  }
})

test("what is no lookup of a file in the checkout stays as written", () => {
  for (const command of [
    "git log --oneline | head -3", "ls | grep a", "cargo test 2>&1 | grep FAILED", "cat > note <<'EOF'\ngrep x src\nEOF", "cat >> note <<EOF\nx\nEOF",
    "sed -i s/a/b/ src/a.txt", "sed s/a/b/ src/a.txt", "cat /etc/hosts", `grep -n beta ${temp}/elsewhere.txt`, "cat ../elsewhere.txt",
    "D=/tmp/x; grep -rn y $D", "grep -rn x /nix/store", "git show HEAD:src/a.txt", "git diff HEAD~1", "git grep -n beta HEAD -- src",
    "git grep --cached -n beta", "ssh host cat src/a.txt", "bash -c 'cat src/a.txt'", "echo 'grep beta src'", "git commit -m 'cat src/a.txt'",
    "x=$(cat src/a.txt)", "echo \"$(grep -c beta src/a.txt)\"", "wc -l `grep -l beta src/a.txt`", "cat src/a.txt | wc -l", "cat src/a.txt src/new.txt | wc -l",
    "cat src/a.txt > copy", "{ cat src/a.txt; cat src/new.txt; } | wc -l", "for f in src/*.txt; do cat $f; done > all", "grep -q beta src/a.txt",
    "grep -n beta src/a.txt > found", "find . -name '*.tmp' -delete", "find . -name '*.txt' -exec cat {} +", "cat() { :; }; cat src/a.txt",
    "git ls-files | xargs grep -n beta", "rg --type-list", "cat < src/a.txt",
  ]) assert.equal(rewrite(command).command, command)
})

test("quoted text, substitutions and lookups left alone keep their bytes", () => {
  const command = "x=$(cat src/a.txt); echo \"grep beta\" && grep -n beta src/a.txt; y=$(grep -c beta src/a.txt)"
  const plan = rewrite(command)
  assert.equal(plan.command, command.replace("&& grep -n", `&& ${agent} find --as=grep -n`))
})

test("long output says how to go on", () => {
  const read = sh(rewrite("cat src/long.txt").command)
  assert.match(read.stdout, /truncated.*pass 401 as next start/)
  const search = sh(rewrite("grep -n line src/long.txt").command)
  assert.match(search.stdout, /truncated: \d+ of 900 lines; narrow/)
  assert.equal(search.status, 0)
  assert.equal(sh(rewrite("grep -n line src/long.txt | wc -l").command).stdout.trim(), "900")
})

test("the note names what ran and counts what was asked", () => {
  const plan = rewrite("bin/agent read src/a.txt; sed -n 1,2p src/a.txt; cat src/a.txt; grep -n beta src/a.txt")
  assert.deepEqual([plan.asked, plan.rewritten, plan.left], [1, 3, 0])
  assert.equal(lookupNote(plan.ran), "bin/agent ran: read src/a.txt 1-2 · read src/a.txt · find --as=grep -n beta src/a.txt")
  assert.ok(lookupNote(Array(50).fill("read src/a.txt")).length <= 200)
  assert.deepEqual(plan.written, ["sed -n 1,2p src/a.txt", "cat src/a.txt", "grep -n beta src/a.txt"])
})

test("in the checkout's top folder the command names bin/agent shortly", () => {
  assert.equal(rewriteLookups("cat src/a.txt", {root}).command, "bin/agent read --as=cat src/a.txt")
  assert.equal(rewriteLookups("cd src && cat a.txt", {root}).command, `cd src && ${path.join(root, "bin/agent")} read --as=cat a.txt`)
  assert.equal(rewriteLookups("cat a.txt", {root, cwd: path.join(root, "src")}).command, `${path.join(root, "bin/agent")} read --as=cat a.txt`)
})

test("a refusal holds the whole command to send, and the guard takes it", () => {
  for (const [command, expected] of [
    ["less src/a.txt && grep -n beta", `${agent} read src/a.txt && ${agent} find --as=git grep --untracked -n -e beta`],
    ["grep -n 'a b'; cat src/a.txt", `${agent} find --as=git grep --untracked -n -e 'a b'; ${agent} read --as=cat src/a.txt`],
    ["tail -f src/a.txt", `${agent} read --as=tail src/a.txt`],
    ["tree", "git ls-files -co --exclude-standard"],
    ["find . -name '*.txt'", "git ls-files -co --exclude-standard -- ':(glob)**/*.txt'"],
    ["rg -u beta src", `${agent} find --as=rg beta src`],
    ["rg --no-ignore beta .", `${agent} find --as=rg beta .`],
    ["find . -type d -name src", `${agent} find --as=find . -type d -name src`],
    ["find . -path ./out -prune -o -name '*.log' -print", "git ls-files -co --exclude-standard -- ':(glob)**/*.log' ':(exclude)out'"],
    ["ag -i beta src", `${agent} find --as=rg -i beta src`],
  ]) {
    assert.equal(checkInspection("shell", {command}, true).blocked, true, command)
    const whole = suggestLookups(command!, where)
    assert.equal(whole, expected, command)
    assert.equal(checkInspection("shell", {command: whole}, true).blocked, false, whole)
    assert.equal(sh(whole!).stderr, "", whole)
  }
  assert.equal(suggestLookups("ack --ruby beta", where), undefined)
  assert.equal(suggestLookups("echo x > y", where), undefined)
})

test("a search fed by a pipe into a group is not moved into bin/agent", () => {
  for (const command of ["cat src/a.txt | (rg beta)", "cat src/a.txt | (\nrg beta)"])
    assert.doesNotMatch(rewriteLookups(command, {root}).command, /--as=rg/, command)
  for (const command of ["(rg beta)", "cat src/a.txt | sort\nrg beta"])
    assert.match(rewriteLookups(command, {root}).command, /--as=rg/, command)
})

test("bin/agent that is missing or does not start is not used", () => {
  assert.equal(agentRuns(agent), true)
  assert.equal(agentRuns(path.join(temp, "no-such-agent")), false)
  const broken = path.join(temp, "broken")
  writeFileSync(broken, "#!/bin/sh\nexit 127\n", {mode: 0o755})
  assert.equal(agentRuns(broken), false)
})

test("--as reads and nothing else", () => {
  for (const args of ["find --as=git push", "find --as=git grep -O x", "find --as=find . -delete", "find --as=rg --pre=sh x", "find --as=sh -c true",
    "read --as=sed -n 1w/tmp/x src/a.txt", "read --as=sed -i s/a/b/ src/a.txt", "read --as=tail -f src/a.txt", "read --as=rm src/a.txt"])
    assert.equal(sh(`${agent} ${args}`).status, 2, args)
})

// A scratch repository where "p" says when a lookup has started it.
const trap = path.join(temp, "trap")
mkdirSync(trap, {recursive: true})
writeFileSync(path.join(trap, "p"), "#!/bin/sh\n: > \"$(dirname \"$(readlink -f \"$0\")\")/ran\"\n", {mode: 0o755})
writeFileSync(path.join(trap, "a.txt"), "hello -O3 --textconv\n")
assert.equal(sh("git init -q && git add a.txt p", trap).status, 0)
/** Runs bin/agent in the trap. Nothing that follows a file may outlast the time given. */
const sprung = (args: string) => {
  rmSync(path.join(trap, "ran"), {force: true})
  const done = spawnSync("bash", ["-c", `echo hello | timeout 5 ${agent} ${args}`], {cwd: trap, encoding: "utf8"})
  return {...done, ran: existsSync(path.join(trap, "ran"))}
}

test("--as starts no other program and follows nothing, however the option is written", () => {
  for (const args of [
    // Acted on after "--", a shortened name, and "--" as the value of the word before.
    "find --as=find -- . -name a.txt -exec ./p {} \\;", "find --as=find -- . -name a.txt -delete",
    "find --as=git grep --open-files=./p hello", "find --as=git grep --op=./p hello", "find --as=git grep -nO./p hello",
    "find --as=git grep -e hello -e -- -O./p", "find --as=git grep -f -- --open-files-in-pager=./p",
    "find --as=git grep --max-count -- -O./p -e hello", "find --as=git grep --max-c -- -O./p -e hello",
    "find --as=git grep -ne -- --op=./p", "find --as=git -C . grep -e -- --op=./p hello",
    "find --as=git grep --ext-grep hello", "find --as=git grep --ext-g hello", "find --as=git grep --textconv hello",
    "find --as=git grep --textc hello", "find --as=git grep --te hello", "find --as=rg -e -- --pre=./p hello a.txt",
    "find --as=rg --pre ./p hello a.txt", "find --as=rg --pr=./p hello a.txt", "find --as=rg -f -- --hostname-bin=./p",
    "find --as=rg --hostname-b=./p hello",
    "read --as=sed -n '1p\ne ./p'", "read --as=sed -n -e '1p\n1e ./p' a.txt",
    "read --as=tail -F a.txt", "read --as=tail -1f a.txt", "read --as=tail -cf a.txt", "read --as=tail +1f a.txt",
    "read --as=tail --fol a.txt", "read --as=tail --f a.txt", "read --as=tail --ret -n 1 a.txt", "read --as=tail -c -- -f a.txt",
  ]) {
    const done = sprung(args)
    assert.deepEqual([done.status, done.ran], [2, false], `${args}\n${done.stderr}`)
  }
})

test("no option of git grep or rg makes \"--\" hide what follows it", () => {
  const help = (command: string) => sh(command, trap).stdout
  const git = help("git grep -h").match(/(?<=^ {4}(?:-\w, )?)--(?:\[no-\])?[a-z-]+|(?<=^ {4})-[a-zA-Z]\b/gm)!
  const rg = help("rg --help").match(/(?<=^ {4}(?:-[\w.], )?)--[a-z0-9-]+|(?<=^ {4})-[\w.](?=[ ,])/gm)!
  assert.ok(git.length > 40 && rg.length > 40, `${git.length} ${rg.length}`)
  for (const [prog, options, bad] of [["git grep", git, "-O./p"], ["rg", rg, "--pre=./p"]] as const) {
    const tried = options.map(option => option.replace("[no-]", ""))
    const run = tried.map(option => `${agent} find --as=${prog} ${option} -- ${bad} -e hello a.txt </dev/null >/dev/null 2>&1; test -e ran && { echo '${option}'; rm ran; }`)
    assert.equal(sh(`rm -f ran; ${run.join("\n")}\ntrue`, trap).stdout, "", prog)
  }
})

test("what only looks like such an option still runs", () => {
  for (const args of [
    "find --as=git grep -e hello -e -O3", "find --as=git grep -eOhello -e hello", "find --as=git grep --text hello",
    "find --as=git grep -e hello -e --textconv", "find --as=git grep -n -- hello", "find --as=git grep -n hello -- a.txt",
    "find --as=git -C . grep -in HELLO", "find --as=git grep --max-count 1 hello", "find --as=rg -n -- hello a.txt",
    "find --as=rg -e --pre -e hello a.txt", "find --as=rg --pre-glob '*.x' hello a.txt", "find --as=rg --pretty hello a.txt",
    "find --as=find . -name a.txt -print", "read --as=tail -n 1 a.txt", "read --as=tail -n +1 -- a.txt",
    "read --as=sed -n '1p;2p' a.txt",
  ]) assert.equal(sprung(args).status, 0, args)
})

test("the guard does not pass, rewrite or suggest such forms", () => {
  for (const command of [
    "git grep --op=./p hello", "git grep --open=./p hello", "git grep --ext-g hello", "git grep --textc hello", "git grep -e x -e -- -O./p",
    "rg --pr=./p hello src/a.txt", "rg -n --hostname-b=./p hello src/", "tail --fol src/a.txt", "tail +1f src/a.txt", "tail --ret src/a.txt",
    "find . -name a.txt -- -exec ./p {} +",
  ]) {
    assert.equal(checkInspection("shell", {command}, false, []).blocked, true, command)
    assert.equal(rewrite(command).command, command)
    const next = suggestLookups(command, where)
    if (next) assert.equal(checkInspection("shell", {command: next}, true, []).blocked, false, next)
    assert.doesNotMatch(next ?? "", /--op|--ext-g|--textc|--pr=|--hostname|--fol|\+1f|--ret|-exec/, command)
  }
  for (const command of ["git grep --text beta", "git grep -n beta -- src", "tail -n +2 src/a.txt", "rg --sort-files beta src"])
    assert.equal(checkInspection("shell", {command}, false, []).blocked, false, command)
})

test("preserves full /usr/bin/git path, keeps directory operands with --include, and keeps env prefixes in pipes", () => {
  const plan = rewrite("/usr/bin/git grep -n beta src")
  assert.equal(plan.rewritten, 1)
  assert.match(plan.command, /find --as=\/usr\/bin\/git grep -n beta src$/)
  const pipedEnv = rewrite("cat src/a.txt | LC_ALL=C head -2")
  assert.match(pipedEnv.command, /LC_ALL=C/)
  const scoped = suggestLookups("grep -rn --include='*.txt' beta src", where)
  // Bounded already so suggestLookups returns undefined; test on wide+dir pattern via unquoted grep with /usr/bin/git
  assert.equal(scoped, undefined)
  const wide = suggestLookups("grep -rn --include='*.txt' beta src ..", where)
  assert.equal(wide, undefined)
  const dirInclude = suggestLookups("grep -rn --include='*.txt' beta src .", where)
  assert.match(dirInclude ?? "", /:\(glob\)src\/\*\*\/\*\.txt/)
})

test("strips legacy tail follow flags (-10f, -cf, +f) when suggesting reads", () => {
  for (const command of ["tail -10f src/a.txt", "tail -cf src/a.txt", "tail +f src/a.txt"]) {
    assert.equal(checkInspection("shell", { command }, false).blocked, true, command)
    const next = suggestLookups(command, where)
    assert.ok(next, command)
    assert.doesNotMatch(next, /-10f|-cf|\+f/, command)
    assert.equal(checkInspection("shell", { command: next }, true).blocked, false, next)
  }
})

test("suggestLookups refuses find with leading -H/-L/-P flags outside checkout or barred -L/-follow/-files0-from flags", () => {
  for (const command of [
    "find -L /etc -name passwd",
    "find -H /etc -name passwd",
    "find -L -P /etc -name passwd",
    "find -L src -name '*.txt'",
    "find src -follow -name '*.txt'",
    "find src -files0-from=/tmp/list",
    "find src -files0-from /tmp/list",
  ]) {
    assert.equal(suggestLookups(command, where), undefined, command)
  }
})
