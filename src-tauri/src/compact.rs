//! LLM compaction (`/compact`): summaries replace older turns so long
//! sessions keep working inside the context window without silent trimming.

use crate::models::{Block, Message, ProviderConfig, Role};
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

fn is_clean_start(m: &Message) -> bool {
    m.role == Role::User
        && !m.blocks.is_empty()
        && !m.blocks.iter().any(|b| matches!(b, Block::ToolResult { .. }))
}

/// Index where the kept tail starts: at least `keep` messages are kept, and
/// the tail always begins on a plain user turn (so tool-result pairing stays
/// valid). Returns 0 when there is nothing older to compact.
pub fn pick_cut(messages: &[Message], keep: usize) -> usize {
    if messages.len() <= keep {
        return 0;
    }
    let mut cut = messages.len() - keep;
    while cut > 0 && !is_clean_start(&messages[cut]) {
        cut -= 1;
    }
    cut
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
) -> Result<String, String> {
    let transcript = shorten_middle(transcript, 80_000);
    let system = "You compress coding-agent conversation history. Produce a dense, faithful summary that preserves: the user's goals and constraints, decisions made, files created or edited with exact paths and what changed, commands run and their outcomes, unresolved errors, and the current state / next steps. Use short bullet sections. Do not invent details that are not in the transcript.";
    let prompt = format!(
        "Summarize the earlier conversation segment below so work can continue without the full transcript. Capture everything needed to pick up where it left off.\n\n<transcript>\n{transcript}\n</transcript>"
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
            4_096,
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
