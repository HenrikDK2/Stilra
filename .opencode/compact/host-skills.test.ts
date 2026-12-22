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
