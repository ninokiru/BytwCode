use crate::agents;
use crate::models::{
    Block, Message, ProviderConfig, Role,
};
use crate::providers::StreamEvent;
use crate::{providers, tools};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::AppHandle;

pub(crate) use crate::loop_core::run_turn;
use crate::events::emit;

pub(crate) fn system_prompt(cwd: &str, agent: &agents::AgentDef) -> String {
    let can_edit = agent.tools.iter().any(|t| t == "edit");
    let can_delegate = agent.tools.iter().any(|t| t == "task");
    let can_todo = agent.tools.iter().any(|t| t == "todo_write");
    let can_fetch = agent.tools.iter().any(|t| t == "fetch");

    let mut rules = String::new();
    rules.push_str(
        "- Use the read/glob/grep/list tools to inspect the codebase before answering questions about it.\n",
    );
    rules.push_str(
        "- Tool results are capped and older history is trimmed to fit the context window: keep reads targeted (grep first, list to orient in a directory, read with offset/limit for large files) instead of dumping whole trees or whole files.\n",
    );
    if can_edit {
        rules.push_str(
            "- Prefer edit over write for existing files; read a file before editing it. Use multi_edit to apply several replacements (possibly across files) in one call — it writes nothing if any edit fails.\n",
        );
        rules.push_str("- Keep changes minimal and focused; do not rewrite unrelated code.\n");
        rules.push_str(
            "- Project memory: durable knowledge (build commands, conventions, recurring pitfalls, architecture decisions) belongs in `.bytwcode/memory.md`. When you learn something a future session must know, append a short bullet there with the edit tool instead of restating it in chat.\n",
        );
    }
    if can_fetch {
        rules.push_str(
            "- Use fetch to read an http(s) URL (docs, changelogs, API references) when you need current external information; it returns plain text.\n",
        );
    }
    if can_todo {
        rules.push_str(
            "- For any multi-step task, keep a short task list with todo_write: one item in_progress at a time, mark items completed as soon as they are done. Skip it for single trivial steps.\n",
        );
    }
    rules.push_str("- Keep responses concise and concrete. Show short code snippets when useful.\n");
    if can_edit {
        rules.push_str("- After making changes, briefly summarize what you did.\n");
    }
    if can_delegate {
        rules.push_str(
            "- Use the task tool to delegate broad, independent research to subagents so the main conversation stays small: hunting for where something lives across many files, scanning the codebase for a pattern, or a multi-step investigation. `subagent_type: \"explore\"` is a fast read-only searcher; `\"general\"` is a multi-step worker (it can edit or run commands only for tools the user already granted this session).\n\
             - Each subagent starts with fresh context and cannot see this conversation: put the goal, all paths/context and the exact questions in its `prompt`. Send several `task` calls in one message when the work is independent — they run in parallel. Don't delegate a single quick lookup, and don't redo work you already delegated.\n",
        );
    }

    format!(
        "You are BytwCode, an AI coding agent running inside a desktop app on the user's machine.\n\
Working directory: {cwd}\n\
OS: Windows.\n\n\
Current agent: {agent_name}\n\
{role}\n\n\
Rules:\n{rules}",
        agent_name = agent.name,
        role = agent.role_prompt,
    )
}

/// Appends project-level rules (`AGENTS.md`, `.bytwcode/rules.md`, config
/// `rules`) and states the auto-check command when configured.
pub(crate) fn with_project_rules(mut base: String, cwd: &str, repo_map: Option<&str>) -> String {
    let rules = crate::project::rules_for(cwd);
    if !rules.is_empty() {
        base.push_str("\n\nProject rules (from the repository — follow them):\n");
        base.push_str(&rules);
    }
    if let Some(map) = repo_map {
        base.push_str("\n\n");
        base.push_str(map);
    }
    base.push_str(&crate::project::skills_prompt(cwd));
    if let Some(cmd) = crate::project::check_command(cwd) {
        base.push_str(&format!(
            "\n\nAfter each file edit the app automatically runs this project check command and appends its output to your last tool result:\n```\n{cmd}\n```\nFix any failures it reports before finishing."
        ));
    }
    base
}

// ── Context-window management ────────────────────────────────────────────────
// No tokenizer ships with the app, so sizes are estimated at ~4 chars/token.
// The goal is preventing "context length exceeded" errors on long agent loops
// with large-context models: drop the oldest turns until the history fits the
// configured window, and if a single huge tool result still doesn't fit,
// compact tool outputs before giving up.

use crate::context::estimate_tokens;

pub(crate) fn message_tokens(m: &Message) -> usize {
    let mut n = 4usize;
    for b in &m.blocks {
        n += match b {
            Block::Text { text } => estimate_tokens(text),
            Block::Thinking { thinking, signature } => {
                estimate_tokens(thinking) + estimate_tokens(signature)
            }
            Block::ToolUse { name, input, .. } => {
                estimate_tokens(name) + estimate_tokens(&input.to_string())
            }
            Block::ToolResult { content, .. } => estimate_tokens(content),
            // Vision input is charged per image, not per base64 byte.
            Block::Image { .. } => 1_600,
        };
    }
    n
}

/// A message that can legally start a request: a plain user turn (not an
/// assistant turn and not an orphaned tool_result user turn).
pub(crate) fn is_valid_start(m: &Message) -> bool {
    m.role == Role::User
        && !m.blocks.is_empty()
        && !m.blocks.iter().any(|b| matches!(b, Block::ToolResult { .. }))
}

/// Clamps single oversized non-tool-result blocks (a giant user paste, a
/// huge assistant reply, a massive tool-call input) that tool-result
/// compaction alone can never shrink.
fn clamp_oversized(messages: &[Message], max_block_chars: usize) -> Vec<Message> {
    messages
        .iter()
        .map(|m| {
            let needs = m.blocks.iter().any(|b| match b {
                Block::Text { text } => text.chars().count() > max_block_chars,
                Block::ToolUse { input, .. } => {
                    input.to_string().chars().count() > max_block_chars
                }
                _ => false,
            });
            if !needs {
                return m.clone();
            }
            let blocks: Vec<Block> = m
                .blocks
                .iter()
                .map(|b| match b {
                    Block::Text { text } if text.chars().count() > max_block_chars => {
                        Block::Text { text: shorten_middle(text, max_block_chars) }
                    }
                    Block::ToolUse { id, name, input } if input.to_string().chars().count() > max_block_chars => {
                        Block::ToolUse {
                            id: id.clone(),
                            name: name.clone(),
                            input: serde_json::Value::String(shorten_middle(
                                &input.to_string(),
                                max_block_chars,
                            )),
                        }
                    }
                    other => other.clone(),
                })
                .collect();
            Message { id: m.id.clone(), role: m.role, blocks, created_at: m.created_at.clone() }
        })
        .collect()
}

/// Helper shared with the clamp step (same head+tail style as tool results).
fn shorten_middle(text: &str, cap: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= cap {
        return text.to_string();
    }
    let head_n = cap * 2 / 3;
    let tail_n = cap / 4;
    let head: String = chars[..head_n].iter().collect();
    let tail: String = chars[chars.len() - tail_n..].iter().collect();
    let omitted = chars.len().saturating_sub(head_n + tail_n);
    format!("{head}
… [{omitted} chars omitted to fit the context window]
{tail}")
}

/// Returns a copy of `messages` that fits `budget` estimated tokens, dropping
/// the oldest turns first. Always starts on a valid user turn so both the
/// Anthropic and OpenAI message formats stay valid. The bool reports whether
/// the result actually fits — the caller must NOT send the request when it
/// is false (final request budget guard).
pub(crate) fn fit_history(messages: &[Message], budget: usize) -> (Vec<Message>, bool) {
    if messages.is_empty() {
        return (Vec::new(), true);
    }
    // Pass 0: clamp single oversized blocks (giant pastes, huge tool inputs).
    // The cap adapts to the budget (~4 chars/token, so budget*4 chars ≈ one
    // full budget for ONE block) but never exceeds 40k chars.
    let clamp_cap = (budget.saturating_mul(4)).clamp(8_000, 40_000);
    let messages = clamp_oversized(messages, clamp_cap);
    let starts: Vec<usize> = (0..messages.len())
        .filter(|&i| is_valid_start(&messages[i]))
        .collect();
    // Shrink pass runs over the WHOLE history (from the first valid start),
    // not just the newest turn — otherwise tool results in older turns are
    // dropped wholesale instead of shrunk (priority: shrink before drop).
    let Some(&base_start) = starts.first() else {
        return (messages.to_vec(), true);
    };

    // Priority order when over budget (cheapest information loss first):
    // 1. Shrink bulky tool-result payloads (build logs, dumps) — the turns
    //    stay, only the noise goes.
    // 2. Drop the oldest turns.
    // 3. Clamp remaining oversized blocks harder (final guard reports
    //    failure if even that cannot fit).
    // Reserve room for the protected goal (first message) so prepending it
    // can never push the request over budget (P1 fix).
    let goal_tokens = match messages.first() {
        Some(first)
            if is_valid_start(first) && message_tokens(first) <= (budget / 50).max(200) =>
        {
            message_tokens(first)
        }
        _ => 0,
    };
    let with_goal = budget.saturating_sub(goal_tokens);

    let kept_full = &messages[base_start..];
    let full_total: usize = kept_full.iter().map(message_tokens).sum();
    if full_total <= with_goal {
        return (kept_full.to_vec(), true);
    }
    let shrunk = compact_tool_results(kept_full, with_goal);
    let shrunk_total: usize = shrunk.iter().map(message_tokens).sum();
    if shrunk_total <= with_goal {
        let out = prepend_goal(&shrunk, &messages, budget);
        let fits = out.iter().map(message_tokens).sum::<usize>() <= budget;
        return (out, fits);
    }

    // Pass 2: drop oldest turns until the tail fits.
    let costs: Vec<usize> = messages.iter().map(message_tokens).collect();
    let mut chosen = base_start;
    for &s in starts.iter().rev() {
        chosen = s;
        let tail: usize = costs[s..].iter().sum();
        if tail <= with_goal {
            break;
        }
    }
    let kept = &messages[chosen..];
    let total: usize = costs[chosen..].iter().sum();
    if total <= with_goal {
        let out = prepend_goal(kept, &messages, budget);
        let fits = out.iter().map(message_tokens).sum::<usize>() <= budget;
        return (out, fits);
    }
    let final_shrunk = compact_tool_results(kept, with_goal);
    let fits = final_shrunk.iter().map(message_tokens).sum::<usize>() <= budget;
    (final_shrunk, fits)
}

/// Priority-based selection: the ORIGINAL task context must survive trimming.
/// Message 0 is either the user's initial goal or the compaction summary —
/// when trimming dropped it and it is small, prepend it so the model always
/// knows what it is working on. It is a valid request start (plain user
/// turn), so message-format validity is preserved.
fn prepend_goal(kept: &[Message], all: &[Message], budget: usize) -> Vec<Message> {
    let Some(first) = all.first() else {
        return kept.to_vec();
    };
    if kept.first().map(|m| m.id.as_str()) == Some(first.id.as_str()) {
        return kept.to_vec();
    }
    if !is_valid_start(first) {
        return kept.to_vec();
    }
    // Only protect small goal messages (≤2% of budget); big ones would defeat
    // the purpose of trimming.
    if message_tokens(first) > (budget / 50).max(200) {
        return kept.to_vec();
    }
    let mut out = Vec::with_capacity(kept.len() + 1);
    out.push(first.clone());
    out.extend_from_slice(kept);
    out
}


/// Caps oversized tool_result contents (oldest messages first, all at once)
/// until the estimated size fits. Keeps head + tail of each payload.
fn compact_tool_results(messages: &[Message], budget: usize) -> Vec<Message> {
    let mut cap = 8_000usize;
    loop {
        let mut out: Vec<Message> = Vec::with_capacity(messages.len());
        for m in messages {
            let blocks: Vec<Block> = m
                .blocks
                .iter()
                .map(|b| match b {
                    Block::ToolResult { tool_use_id, content, is_error }
                        if content.chars().count() > cap =>
                    {
                        let chars: Vec<char> = content.chars().collect();
                        let head_n = cap * 2 / 3;
                        let tail_n = cap / 4;
                        let head: String = chars[..head_n].iter().collect();
                        let tail: String = chars[chars.len() - tail_n..].iter().collect();
                        let omitted = chars.len().saturating_sub(head_n + tail_n);
                        Block::ToolResult {
                            tool_use_id: tool_use_id.clone(),
                            content: format!(
                                "{head}\n… [{omitted} chars omitted to fit the context window]\n{tail}"
                            ),
                            is_error: *is_error,
                        }
                    }
                    other => other.clone(),
                })
                .collect();
            out.push(Message { id: m.id.clone(), role: m.role, blocks, created_at: m.created_at.clone() });
        }
        let total: usize = out.iter().map(message_tokens).sum();
        if total <= budget || cap <= 400 {
            return out;
        }
        cap /= 2;
    }
}

pub(crate) struct StreamOutcome {
    pub(crate) text: String,
    /// Real usage reported by the provider for this step, when available.
    pub(crate) usage: Option<crate::providers::Usage>,
    /// Accumulated reasoning/thinking text for this step.
    pub(crate) thinking: String,
    /// Anthropic thinking signature (non-empty only when extended thinking was on).
    pub(crate) signature: String,
    pub(crate) tool_calls: Vec<(String, String, Value)>,
    pub(crate) error: Option<String>,
    pub(crate) cancelled: bool,
}

/// Streams one model step and assembles its text + tool calls.
///
/// Shared by the main agent (tokens -> `agent://token`) and subagents
/// (streamed text -> `agent://task-progress` with the task tool id) so both
/// paths get the same interruption/error handling.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn stream_step(
    app: &AppHandle,
    event: &str,
    base: Value,
    cfg: ProviderConfig,
    model: String,
    system: String,
    messages: Vec<Message>,
    defs: Vec<tools::ToolDef>,
    max_tokens: u32,
    context_limit: u32,
    thinking_budget: u32,
    cancel: &Arc<AtomicBool>,
) -> StreamOutcome {
    // Unified budget: system + tool schemas + output/thinking reserve come
    // off the model's effective window first; history gets the remainder.
    let budget = crate::context::budget(context_limit, max_tokens, thinking_budget, &system, &defs);
    let hist_budget = budget.history.unwrap_or(1_000);
    let (fit, fits) = fit_history(&messages, hist_budget);
    let dropped = messages.len().saturating_sub(fit.len());
    let system = if dropped > 0 && !messages.is_empty() {
        format!(
            "{system}\n\n[Note: {dropped} earlier message(s) were trimmed to fit the context window. Do not assume their contents; re-read files if you need them.]"
        )
    } else {
        system
    };

    // Context diagnostics (P1): one honest snapshot per step so the UI can
    // show WHY history gets trimmed or compacted. Payload keeps `session`.
    let history_tokens: usize = fit.iter().map(message_tokens).sum();
    // Exact-tokenizer tier: Anthropic's count_tokens endpoint gives the real
    // input size for the trimmed request; every other provider (and any
    // failure) falls back to the class-aware estimator.
    // The request echoes thinking blocks back only when extended thinking is
    // actually enabled for this call — mirror that in the exact count.
    let thinking_on = thinking_budget > 0 && cfg.capabilities.reasoning;
    let (request_total, exact) = if cfg.kind.is_anthropic() {
        match crate::providers::anthropic::count_request(
            &cfg,
            &model,
            &system,
            &fit,
            &defs,
            thinking_on,
        )
        .await
        {
            Some(n) => (n, true),
            None => (budget.request_estimate(history_tokens), false),
        }
    } else {
        (budget.request_estimate(history_tokens), false)
    };

    let mut diag = base.clone();
    if let Some(obj) = diag.as_object_mut() {
        obj.insert("system_tokens".into(), json!(budget.system_tokens));
        obj.insert("tool_tokens".into(), json!(budget.tool_tokens));
        obj.insert("history_tokens".into(), json!(history_tokens));
        obj.insert("limit".into(), json!(budget.limit));
        obj.insert("output_reserve".into(), json!(budget.output_reserve));
        obj.insert(
            "pct".into(),
            json!(((request_total as f64 / budget.limit as f64)
                * 100.0)
                .round()
                .clamp(0.0, 100.0) as u64),
        );
        obj.insert("dropped".into(), json!(dropped));
        obj.insert("exact".into(), json!(exact));
    }
    emit(app, "agent://context-diagnostics", diag);

    // Final request budget guard (P0): never send a request we know exceeds
    // the window — fail loudly with an actionable message instead of letting
    // the provider reject it after the user waited.
    if !fits || request_total + budget.output_reserve > budget.limit {
        return StreamOutcome {
            text: String::new(),
            usage: None,
            thinking: String::new(),
            signature: String::new(),
            tool_calls: Vec::new(),
            error: Some(format!(
                "Context window exceeded even after trimming (need ~{} tokens{}, limit {}, output reserve {}). Start a new chat, run /compact, or lower the output limit in Settings.",
                request_total,
                if exact { " exact" } else { " estimated" },
                budget.limit,
                budget.output_reserve
            )),
            cancelled: false,
        };
    }

    let (tx, mut rx) = tokio::sync::mpsc::channel::<StreamEvent>(128);
    tauri::async_runtime::spawn(async move {
        providers::stream_chat(
            cfg,
            model,
            system,
            fit,
            defs,
            max_tokens,
            thinking_budget,
            tx,
        )
        .await;
    });

    let mut text = String::new();
    let mut thinking = String::new();
    let mut signature = String::new();
    let mut order: Vec<usize> = Vec::new();
    let mut acc: HashMap<usize, (String, String, String)> = HashMap::new();
    let mut stream_err: Option<String> = None;
    let mut was_cancelled = false;
    let mut usage: Option<crate::providers::Usage> = None;

    loop {
        let wake = tokio::select! {
            maybe = rx.recv() => Some(maybe),
            _ = tokio::time::sleep(Duration::from_millis(250)) => None,
        };
        if cancel.load(Ordering::Relaxed) {
            was_cancelled = true;
            break;
        }
        let Some(maybe) = wake else { continue };
        let Some(ev) = maybe else { break };

        match ev {
            StreamEvent::TextDelta(delta) => {
                text.push_str(&delta);
                let mut payload = base.clone();
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("delta".to_string(), Value::String(delta));
                }
                emit(app, event, payload);
            }
            StreamEvent::ReasoningDelta(delta) => {
                thinking.push_str(&delta);
                // Always routed to `agent://reasoning` (the subagent base also
                // carries `id`, which the UI uses to keep it out of the main
                // stream).
                let mut payload = base.clone();
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("delta".to_string(), Value::String(delta));
                }
                emit(app, "agent://reasoning", payload);
            }
            StreamEvent::ThinkingSignatureDelta(sig) => {
                signature.push_str(&sig);
            }
            StreamEvent::ToolUseStart { index, id, name } => {
                if !acc.contains_key(&index) {
                    order.push(index);
                }
                let entry = acc.entry(index).or_default();
                entry.0 = id;
                entry.1 = name;
            }
            StreamEvent::ToolUseDelta { index, json_fragment } => {
                if !acc.contains_key(&index) {
                    order.push(index);
                }
                acc.entry(index).or_default().2.push_str(&json_fragment);
            }
            StreamEvent::ToolUseEnd { .. } => {}
            StreamEvent::Usage(u) => {
                usage = Some(u);
            }
            StreamEvent::Done => break,
            StreamEvent::Error(msg) => {
                stream_err = Some(msg);
                break;
            }
        }
    }

    let mut tool_calls: Vec<(String, String, Value)> = Vec::new();
    for idx in &order {
        let Some((id, name, args)) = acc.get(idx) else { continue };
        if name.is_empty() {
            continue;
        }
        let input: Value = if args.trim().is_empty() {
            Value::Object(serde_json::Map::new())
        } else {
            serde_json::from_str(args).unwrap_or(Value::Null)
        };
        tool_calls.push((id.clone(), name.clone(), input));
    }

    StreamOutcome {
        text,
        usage,
        thinking,
        signature,
        tool_calls,
        error: stream_err,
        cancelled: was_cancelled,
    }
}

#[cfg(test)]
mod context_tests {
    use super::*;
    use crate::models::Block;

    fn user_text(id: &str, text: &str) -> Message {
        let mut m = Message::new(Role::User, vec![Block::text(text)]);
        m.id = id.into();
        m
    }

    fn tool_result(id: &str, tool_use_id: &str, content: &str) -> Message {
        let mut m = Message::new(
            Role::User,
            vec![Block::ToolResult {
                tool_use_id: tool_use_id.into(),
                content: content.into(),
                is_error: false,
            }],
        );
        m.id = id.into();
        m
    }

    #[test]
    fn giant_paste_is_clamped() {
        let paste = "x".repeat(200_000);
        let messages = vec![user_text("u1", "task"), user_text("u2", &paste)];
        let (fit, fits) = fit_history(&messages, 8_000);
        assert!(fits, "clamping should make a giant paste fit");
        for m in &fit {
            for b in &m.blocks {
                if let Block::Text { text } = b {
                    assert!(
                        text.chars().count() <= 45_000,
                        "text block still {} chars",
                        text.chars().count()
                    );
                }
            }
        }
    }

    #[test]
    fn tool_results_shrink_before_turns_are_dropped() {
        let big = "y".repeat(120_000);
        let messages = vec![
            user_text("u1", "goal"),
            tool_result("r1", "t1", &big),
            user_text("u2", "follow-up question"),
        ];
        let (fit, fits) = fit_history(&messages, 6_000);
        assert!(fits);
        // Priority: the turn stays, the payload shrinks.
        assert!(fit.iter().any(|m| m.id == "u2"), "newest turn must survive");
        assert!(
            fit.iter().any(|m| m.id == "u1" || m.id == "r1"),
            "shrinking (not dropping) should preserve the older turn"
        );
        let has_marker = fit.iter().any(|m| {
            m.blocks.iter().any(|b| match b {
                Block::ToolResult { content, .. } => content.contains("chars omitted"),
                _ => false,
            })
        });
        assert!(has_marker, "tool result must carry the truncation marker");
    }

    #[test]
    fn original_goal_survives_trim() {
        let messages = vec![
            user_text("u1", "Build the payment module with retries"),
            tool_result("r1", "t1", "z".repeat(50_000).as_str()),
            user_text("u2", "continue"),
            tool_result("r2", "t2", "z".repeat(50_000).as_str()),
            user_text("u3", "keep going"),
        ];
        let (fit, fits) = fit_history(&messages, 4_000);
        assert!(fits);
        assert_eq!(
            fit.first().map(|m| m.id.as_str()),
            Some("u1"),
            "the original task message must be preserved by priority selection"
        );
    }

    #[test]
    fn trimming_always_starts_on_a_valid_turn() {
        let messages = vec![
            user_text("u1", "goal"),
            tool_result("r1", "t1", "a"),
            user_text("u2", "q2"),
            tool_result("r2", "t2", "b"),
            user_text("u3", "q3"),
        ];
        let (fit, _) = fit_history(&messages, 60);
        assert!(!fit.is_empty());
        assert!(is_valid_start(&fit[0]), "request must start on a user turn");
    }
}
