//! LLM compaction (`/compact`): summaries replace older turns so long
//! sessions keep working inside the context window without silent trimming.

use crate::models::{Block, Message, ProviderConfig, Role, Session};
use crate::providers::StreamEvent;
use crate::tools::truncate_chars;

/// Plain-text transcript of a slice of messages for the summarizer prompt.
pub fn transcript(messages: &[Message], per_result_chars: usize, total_cap: usize) -> String {
    let mut out = String::new();
    for m in messages {
        let role = match m.role {
            Role::User => "USER",
            Role::Assistant => "ASSISTANT",
        };
        let mut line = String::new();
        for b in &m.blocks {
            match b {
                Block::Text { text } => {
                    let t = text.trim();
                    if !t.is_empty() {
                        line.push_str(t);
                        line.push('\n');
                    }
                }
                Block::Thinking { .. } => {}
                Block::ToolUse { name, input, .. } => {
                    let compact = truncate_chars(&input.to_string(), 300);
                    line.push_str(&format!("[called tool {name} with {compact}]\n"));
                }
                Block::ToolResult { content, is_error, .. } => {
                    let label = if *is_error { "tool error" } else { "tool result" };
                    let body = truncate_chars(content, per_result_chars);
                    line.push_str(&format!("[{label}: {body}]\n"));
                }
                Block::Image { .. } => line.push_str("[image attached]\n"),
            }
        }
        let line = line.trim();
        if !line.is_empty() {
            out.push_str(role);
            out.push_str(":\n");
            out.push_str(line);
            out.push_str("\n\n");
        }
        if out.chars().count() >= total_cap {
            out.push_str("… [transcript truncated]\n");
            break;
        }
    }
    if out.chars().count() > total_cap {
        let cut = truncate_chars(&out, total_cap);
        return cut;
    }
    out
}

pub(crate) fn is_clean_start(m: &Message) -> bool {
    m.role == Role::User
        && !m.blocks.is_empty()
        && !m.blocks.iter().any(|b| matches!(b, Block::ToolResult { .. }))
}

/// Index where the kept tail starts: the last `keep_turns` full conversation
/// turns (a turn = a clean user message through to the next clean user
/// message) are kept whole, so tool-call ↔ tool-result pairing never breaks.
/// Returns 0 when there is nothing older to compact.
pub fn pick_cut(messages: &[Message], keep_turns: usize) -> usize {
    // Collect indices of clean turn starts.
    let starts: Vec<usize> = (0..messages.len())
        .filter(|&i| is_clean_start(&messages[i]))
        .collect();
    // Need one more turn boundary than we keep to have something to cut.
    if starts.len() <= keep_turns + 1 {
        return 0;
    }
    // Cut right before the (N - keep)-th turn start.
    let cut_index = starts[starts.len() - keep_turns - 1];
    cut_index
}

fn shorten_middle(text: &str, cap: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= cap {
        return text.to_string();
    }
    let head_n = cap * 2 / 5;
    let tail_n = cap - head_n;
    let head: String = chars[..head_n].iter().collect();
    let tail: String = chars[chars.len() - tail_n..].iter().collect();
    let omitted = chars.len() - head_n - tail_n;
    format!("{head}\n… [{omitted} chars omitted] …\n{tail}")
}

/// Asks the active provider to summarize the transcript. Returns the summary.
pub async fn summarize(
    cfg: &ProviderConfig,
    model: &str,
    transcript: &str,
    context_limit: u32,
) -> Result<String, String> {
    // Model-aware budget (P2): the summarizer request itself must fit the
    // model's window. ~4 chars/token ASCII-ish → transcript gets 2x the
    // window in chars (≈ half the window in tokens), output gets 1/8.
    // Clamps keep large models at the same 24k/4k as before.
    let limit = (context_limit as usize).max(4_000);
    let transcript = shorten_middle(transcript, (limit * 2).clamp(4_000, 24_000));
    let max_output = ((limit / 8) as u32).clamp(512, 4_096);
    // Structured memory: a FIXED section schema instead of free-form prose.
    // Each section maps to a distinct retrieval need later — the model can
    // find "what changed", "what broke" and "what is next" without re-reading
    // the whole summary.
    let system = "You compress coding-agent conversation history into a structured memory block. Be dense and faithful; never invent details. Use EXACTLY these section headers (omit a section only when truly empty):\n\n## Task & Goals\n- the user's objectives and constraints, verbatim key wording\n\n## Decisions\n- choices made and their why\n\n## Files Changed\n- exact path — what changed (one bullet per file)\n\n## Commands & Results\n- command — outcome (build/test errors verbatim if unresolved)\n\n## Errors / Unresolved\n- open problems with their last known state\n\n## Next Steps\n- concrete remaining work, in order\n\n## Key Facts\n- names, paths, versions, conventions needed later";
    let prompt = format!(
        "Summarize the earlier conversation segment below so work can continue without the full transcript. Follow the section schema from your instructions exactly.\n\n<transcript>\n{transcript}\n</transcript>"
    );

    let msgs = vec![Message::new(Role::User, vec![Block::text(prompt)])];
    let (tx, mut rx) = tokio::sync::mpsc::channel::<StreamEvent>(64);
    let cfg = cfg.clone();
    let model = model.to_string();
    tauri::async_runtime::spawn(async move {
        crate::providers::stream_chat(
            cfg,
            model,
            system.to_string(),
            msgs,
            Vec::new(),
            max_output,
            0,
            tx,
        )
        .await;
    });

    let mut out = String::new();
    while let Some(ev) = rx.recv().await {
        match ev {
            StreamEvent::TextDelta(t) => out.push_str(&t),
            StreamEvent::Done => break,
            StreamEvent::Error(e) => return Err(format!("compaction failed: {e}")),
            _ => {}
        }
    }
    let out = out.trim().to_string();
    if out.is_empty() {
        return Err("compaction produced an empty summary".to_string());
    }
    Ok(out)
}

/// Outcome of a successful history compaction.
pub struct CompactOutcome {
    /// The "[Summary of earlier conversation …]" user message.
    pub summary_user: Message,
    /// The assistant acknowledgement that follows it.
    pub ack: Message,
    /// How many older messages were folded into the summary.
    pub cut: usize,
}

/// Summarizes everything except the last `keep` messages and rebuilds the
/// session in place. Used by `/compact` and by the turn loop's automatic
/// compaction under token pressure.
pub async fn compact_history(
    session: &mut Session,
    cfg: &ProviderConfig,
    model: &str,
    keep: usize,
    context_limit: u32,
) -> Result<CompactOutcome, String> {
    if session.messages.len() <= keep + 1 {
        return Err("Not enough history to compact yet.".to_string());
    }
    let cut = pick_cut(&session.messages, keep);
    if cut == 0 {
        return Err("Nothing older to compact yet.".to_string());
    }
    let transcript = transcript(&session.messages[..cut], 1_500, 80_000);
    let summary = summarize(cfg, model, &transcript, context_limit).await?;

    let summary_user = Message::new(
        Role::User,
        vec![Block::text(format!(
            "[Summary of earlier conversation — {cut} messages were compacted to save context]\n\n{summary}"
        ))],
    );
    let ack = Message::new(
        Role::Assistant,
        vec![Block::text("Understood — continuing from that summary.")],
    );

    let mut new_messages: Vec<Message> = Vec::new();
    new_messages.push(summary_user.clone());
    new_messages.push(ack.clone());
    new_messages.extend(session.messages[cut..].iter().cloned());
    session.messages = new_messages;
    Ok(CompactOutcome { summary_user, ack, cut })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Block;

    fn user_text(id: &str, text: &str) -> Message {
        let mut m = Message::new(Role::User, vec![Block::text(text)]);
        m.id = id.into();
        m
    }

    fn user_tool_result(id: &str, tool_use_id: &str) -> Message {
        let mut m = Message::new(
            Role::User,
            vec![Block::ToolResult {
                tool_use_id: tool_use_id.into(),
                content: "ok".into(),
                is_error: false,
            }],
        );
        m.id = id.into();
        m
    }

    fn assistant_tool_use(id: &str, tool_use_id: &str) -> Message {
        let mut m = Message::new(
            Role::Assistant,
            vec![Block::ToolUse {
                id: tool_use_id.into(),
                name: "read".into(),
                input: serde_json::json!({"path": "a.rs"}),
            }],
        );
        m.id = id.into();
        m
    }

    #[test]
    fn pick_cut_never_splits_a_tool_pair() {
        // turn1: user -> assistant(tool_use) -> user(tool_result)
        // turn2: user -> assistant(text)
        // turn3: user(text)
        let messages = vec![
            user_text("u1", "goal"),
            assistant_tool_use("a1", "t1"),
            user_tool_result("r1", "t1"),
            user_text("u2", "second turn"),
            Message::new(Role::Assistant, vec![Block::text("done")]),
            user_text("u3", "third turn"),
        ];
        let cut = pick_cut(&messages, 1);
        assert_eq!(cut, 3, "cut must land on the second turn's user message");
        assert!(is_clean_start(&messages[cut]));
        // No orphaned tool_result at the boundary.
        assert!(!matches!(&messages[cut].blocks[0], Block::ToolResult { .. }));
    }

    #[test]
    fn pick_cut_returns_zero_when_nothing_to_cut() {
        let messages = vec![user_text("u1", "only turn")];
        assert_eq!(pick_cut(&messages, 1), 0);
    }
}
