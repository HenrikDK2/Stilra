//! Transcript and rollout fixtures of the ledger tests.

pub const SECRET: &str = "SECRET-CONTENT-must-not-leak";

fn usage(read: i64, write: i64, out: i64, thinking: i64) -> String {
    format!(
        "{{\"input_tokens\":2,\"cache_read_input_tokens\":{read},\
         \"cache_creation_input_tokens\":{write},\"output_tokens\":{out},\
         \"output_tokens_details\":{{\"thinking_tokens\":{thinking}}},\
         \"cache_creation\":{{\"ephemeral_1h_input_tokens\":{write}}}}}"
    )
}

fn assistant(ts: &str, id: &str, block: &str, used: &str) -> String {
    format!(
        "{{\"type\":\"assistant\",\"timestamp\":\"{ts}\",\"message\":{{\"id\":\"{id}\",\
         \"model\":\"claude-opus-5-5\",\"content\":[{block}],\"usage\":{used}}}}}"
    )
}

pub fn claude_lines() -> Vec<String> {
    let bash = format!(
        "{{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"Bash\",\
         \"input\":{{\"command\":\"cat AGENTS.md # {SECRET}\"}}}}"
    );
    let write = "{\"type\":\"tool_use\",\"id\":\"t2\",\"name\":\"Bash\",\
                 \"input\":{\"command\":\"cargo test\"}}";
    let result = format!(
        "{{\"type\":\"tool_result\",\"tool_use_id\":\"t1\",\"content\":\"{}\"}}",
        SECRET.repeat(100)
    );
    let refusal = "{\"type\":\"tool_result\",\"tool_use_id\":\"t2\",\
                   \"content\":\"PreToolUse:Bash hook error: Blocked: heredoc\"}";
    let user = |ts: &str, content: String| {
        format!(
            "{{\"type\":\"user\",\"timestamp\":\"{ts}\",\"message\":{{\"content\":{content}}}}}"
        )
    };

    let text = |words: &str| format!("{{\"type\":\"text\",\"text\":\"{words}\"}}");

    vec![
        user("2026-12-10T08:00:00Z", format!("\"{SECRET}\"")),
        format!(
            "{{\"type\":\"attachment\",\"timestamp\":\"2026-12-10T08:00:00Z\",\
             \"attachment\":{{\"type\":\"instructions\"}},\
             \"rendered\":[{{\"content\":\"{SECRET}\"}}]}}"
        ),
        assistant(
            "2026-12-10T08:00:01Z",
            "m1",
            &format!("{{\"type\":\"thinking\",\"thinking\":\"{SECRET}\"}}"),
            &usage(0, 20000, 300, 100),
        ),
        assistant(
            "2026-12-10T08:00:02Z",
            "m1",
            &bash,
            &usage(0, 20000, 300, 100),
        ),
        user("2026-12-10T08:00:03Z", format!("[{result}]")),
        assistant(
            "2026-12-10T08:00:04Z",
            "m2",
            write,
            &usage(20002, 1200, 80, 0),
        ),
        user("2026-12-10T08:00:05Z", format!("[{refusal}]")),
        user(
            "2026-12-10T08:30:00Z",
            format!(
                "[{}]",
                text(&format!("<task-notification>{SECRET}</task-notification>"))
            ),
        ),
        format!(
            "{{\"type\":\"attachment\",\"timestamp\":\"2026-12-10T08:30:00Z\",\
             \"attachment\":{{\"type\":\"hook_additional_context\",\"hookName\":\"Stop\"}},\
             \
             \"rendered\":[{{\"content\":\"{SECRET}\"}}]}}"
        ),
        assistant(
            "2026-12-10T08:30:01Z",
            "m3",
            &text("done"),
            &usage(21202, 900, 40, 0),
        ),
        assistant(
            "2026-12-10T10:00:00Z",
            "m4",
            &text("late"),
            &usage(0, 22200, 10, 0),
        ),
    ]
}

pub fn codex_lines() -> Vec<String> {
    let tokens = |total: i64, input: i64, cached: i64, out: i64, reasoning: i64| {
        format!(
            "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":{{\
             \"total_token_usage\":{{\"total_tokens\":{total}}},\"last_token_usage\":{{\
             \"input_tokens\":{input},\"cached_input_tokens\":{cached},\"output_tokens\":{out},\
             \"reasoning_output_tokens\":{reasoning}}}}}}}}}"
        )
    };

    let arguments = format!(
        "{{\\\"command\\\":[\\\"bash\\\",\\\"-lc\\\",\\\"sed -n 1,20p src/main.rs # {SECRET}\\\"]}}"
    );
    let item = |payload: String| format!("{{\"type\":\"response_item\",\"payload\":{payload}}}");
    let rows = vec![
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"0199abcd-1234\",\"cwd\":\"/repo\"}}"
            .to_string(),
        "{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-5-codex\"}}".to_string(),
        item(format!(
            "{{\"type\":\"message\",\"role\":\"user\",\
             \"content\":[{{\"type\":\"input_text\",\"text\":\"{SECRET}\"}}]}}"
        )),
        item(
            "{\"type\":\"reasoning\",\"summary\":[{\"type\":\"summary_text\",\"text\":\"plan\"}]}"
                .into(),
        ),
        item(format!(
            "{{\"type\":\"function_call\",\"name\":\"shell\",\"arguments\":\"{arguments}\",\
             \"call_id\":\"c1\"}}"
        )),
        tokens(1050, 1000, 0, 50, 20),
        tokens(1050, 1000, 0, 50, 20),
        item(format!(
            "{{\"type\":\"function_call_output\",\"call_id\":\"c1\",\"output\":\"{}\"}}",
            SECRET.repeat(10)
        )),
        item(
            "{\"type\":\"message\",\"role\":\"assistant\",\
             \"content\":[{\"type\":\"output_text\",\"text\":\"ok\"}]}"
                .into(),
        ),
        tokens(2400, 1300, 1000, 50, 0),
    ];

    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let stamp = format!("{{\"timestamp\":\"2026-12-10T09:00:{index:02}.000Z\",");

            row.replacen('{', &stamp, 1)
        })
        .collect()
}
