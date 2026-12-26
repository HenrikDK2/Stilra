import assert from "node:assert/strict"
import { test } from "node:test"
import { dropHostSkills } from "./host-skills.ts"

const HOST = "Skills provide specialized instructions and workflows for specific tasks.\nUse the skill tool to load a skill when a task matches its description.\nThe user may also invoke a skill directly. When that happens, its instructions appear in the conversation as a <skill_content> block, the same shape the skill tool returns. A skill that is already present this way does not need to be invoked again.\n<available_skills>\n  <skill>\n    <id>opencode</id>\n    <name>OpenCode</name>\n    <description>Use this skill for any question about OpenCode itself, including how OpenCode works, using or configuring it, migrating from V1 to V2, troubleshooting it, developing plugins or integrations, using the OpenCode SDK, clients, server, or API, and contributing to the OpenCode codebase. Also use it for OpenCode agents, commands, skills, tools, permissions, MCP servers, providers, models, themes, keybinds, formatters, the CLI, TUI, desktop app, and web app.</description>\n  </skill>\n  <skill>\n    <id>report</id>\n    <name>Report</name>\n    <description>Use when the user wants to report an opencode issue or bug. Collect standard diagnostics, add user-specific reproduction context, and publish the issue with GitHub CLI.</description>\n  </skill>\n</available_skills>"

test("removes the host's own skill list, and only that", () => {
  const system = [{type: "text", text: "Role"}, {type: "text", text: HOST + "\n\nInstructions from: AGENTS.md", metadata: 1}]
  assert.equal(dropHostSkills(system), true)
  assert.deepEqual(system, [{type: "text", text: "Role"}, {type: "text", text: "Instructions from: AGENTS.md", metadata: 1}])
  assert.equal(dropHostSkills(system), false)
  const mine = HOST.replace("</available_skills>", "  <skill>\n    <id>deploy</id>\n  </skill>\n</available_skills>")
  for (const text of [mine, HOST.replace("report</id>", "mine</id>"), "Rules\n" + HOST, HOST.slice(0, -1)]) {
    const parts = [{type: "text", text}]
    assert.equal(dropHostSkills(parts), false)
    assert.deepEqual(parts, [{type: "text", text}])
  }
  for (const odd of [undefined, "x", [], [null], [{text: 1}], Object.freeze([{text: HOST}])]) assert.equal(dropHostSkills(odd), false)
})

const [INTRO, LIST] = [HOST.slice(0, HOST.indexOf("  <skill>")), HOST.slice(HOST.indexOf("  <skill>"), HOST.indexOf("\n</available_skills>"))]
const [OPENCODE, REPORT] = LIST.split(/\n(?= {2}<skill>)/) as [string, string]
const GRILL_ME = "  <skill>\n    <id>grill-me</id>\n    <name>grill-me</name>\n    <description>Talk an idea, design or decision through with the user, one sharp question at a time, until both agree on the best solution. Use when the user says \"grill me\", \"poke holes in this\", \"challenge me\", \"talk it through\" or \"let's find the best solution\", or runs /grill-me. It ends in an agreed decision, not in a plan and not in code.</description>\n  </skill>"
const listing = (...inner: string[]) => `${INTRO}${inner.join("\n")}\n</available_skills>\n\nInstructions`

test("removes any mix of the skills subagents never need", () => {
  for (const blocks of [[OPENCODE], [REPORT], [GRILL_ME], [OPENCODE, REPORT], [GRILL_ME, OPENCODE, REPORT], [OPENCODE, GRILL_ME, REPORT]]) {
    const system = [{type: "text", text: listing(...blocks)}]
    assert.equal(dropHostSkills(system), true, String(blocks.length))
    assert.deepEqual(system, [{type: "text", text: "Instructions"}])
  }
})

test("keeps the whole list next to a project skill or text it does not know", () => {
  const deploy = "  <skill>\n    <id>deploy</id>\n    <name>Deploy</name>\n    <description>Ship it.</description>\n  </skill>"
  for (const text of [
    listing(OPENCODE, REPORT, GRILL_ME, deploy), listing(deploy, OPENCODE), listing(deploy),
    listing(OPENCODE, "Note: read this first", REPORT), listing(OPENCODE, "", REPORT), listing(OPENCODE, REPORT, "  trailing"),
    listing(OPENCODE, REPORT, ""), listing("leading", OPENCODE), listing(""), listing(OPENCODE.replace("\n  </skill>", "")),
    listing(GRILL_ME.replace("one sharp", "one kind")), listing(OPENCODE + " ", REPORT),
    listing(OPENCODE).replace("specialized", "special"), listing(OPENCODE).replace("<available_skills>\n", "<available_skills>"),
  ]) {
    const system = [{type: "text", text}]
    assert.equal(dropHostSkills(system), false, text.slice(-300))
    assert.deepEqual(system, [{type: "text", text}])
  }
})
