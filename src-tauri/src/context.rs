//! Unified context engine: token estimation + request budget.
//!
//! Every stage that touches the context window (auto-compaction, history
//! trimming, the final pre-send guard) reads from THIS module so the numbers
//! stay consistent. No tokenizer ships with the app — the estimator is
//! class-aware (code/JSON vs prose vs CJK vs Vietnamese) and deliberately
//! errs on the high side so we compact before the provider rejects a request.

use crate::tools::ToolDef;

/// Class-aware token estimator.
///
/// - ASCII letters/digits ≈ 4.2 chars/token (prose + identifiers)
/// - ASCII punctuation ≈ 2.5 chars/token (JSON/code tokenize denser)
/// - ASCII whitespace ≈ 4 chars/token
/// - CJK ≈ 1 token/char
/// - other non-ASCII (Vietnamese diacritics, accents, emoji) ≈ 2.2 chars/token
pub fn estimate_tokens(s: &str) -> usize {
    let mut word = 0.0f64;
    let mut punct = 0.0f64;
    let mut space = 0.0f64;
    let mut cjk = 0.0f64;
    let mut other = 0.0f64;
    for c in s.chars() {
        if c.is_ascii() {
            if c.is_ascii_alphanumeric() {
                word += 1.0;
            } else if c.is_whitespace() {
                space += 1.0;
            } else {
                punct += 1.0;
            }
        } else if ('\u{2E80}'..='\u{9FFF}').contains(&c)
            || ('\u{AC00}'..='\u{D7AF}').contains(&c)
            || ('\u{F900}'..='\u{FAFF}').contains(&c)
        {
            cjk += 1.0;
        } else {
            other += 1.0;
        }
    }
    (word / 4.2 + punct / 2.5 + space / 4.0 + cjk + other / 2.2).ceil().max(1.0) as usize
}

/// Token cost of the tool definitions sent with every request (JSON schemas
/// + descriptions). MCP servers can add dozens of tools, so this is part of
/// the fixed budget, not overhead noise.
pub fn tool_schema_tokens(defs: &[ToolDef]) -> usize {
    defs.iter()
        .map(|d| {
            estimate_tokens(&d.name)
                + estimate_tokens(&d.description)
                + estimate_tokens(&d.parameters.to_string())
                + 48
        })
        .sum()
}

/// Fixed reservation analysis for one request.
pub struct Budget {
    /// Effective context window for THIS model (already min()'d with caps).
    pub limit: usize,
    /// Tokens reserved for the reply (max_tokens / provider default).
    pub output_reserve: usize,
    /// Estimated system-prompt cost (rules, memory, skills, repo map).
    pub system_tokens: usize,
    /// Estimated tool-schema cost.
    pub tool_tokens: usize,
    /// What is left for conversation history. `None` = the fixed parts alone
    /// exceed the window — the caller must error out instead of forcing a
    /// tiny history and hoping the provider tolerates it.
    pub history: Option<usize>,
}

/// Computes the unified budget. `thinking_budget` counts against the output
/// side (Anthropic thinking tokens are part of the response). The output
/// reserve is capped at half the window so small-context models still get a
/// usable history slice instead of being starved by a 16k default reserve.
pub fn budget(
    limit: u32,
    max_tokens: u32,
    thinking_budget: u32,
    system: &str,
    defs: &[ToolDef],
) -> Budget {
    let limit = (limit as usize).max(1_000);
    let system_tokens = estimate_tokens(system) + 128;
    let tool_tokens = tool_schema_tokens(defs) + 64;
    let requested = if max_tokens == 0 {
        16_384
    } else {
        (max_tokens as usize).max(1_024)
    };
    // Extended thinking shares the output region.
    let reserve_raw = requested.max(thinking_budget as usize);
    let output_reserve = reserve_raw.min(limit / 2);
    let fixed = output_reserve + system_tokens + tool_tokens + 256;
    let history = limit.checked_sub(fixed).filter(|h| *h >= 1_000);
    Budget { limit, output_reserve, system_tokens, tool_tokens, history }
}

impl Budget {
    /// 80% of the history budget — the auto-compaction trigger point.
    pub fn compact_threshold(&self) -> u64 {
        let h = self.history.unwrap_or_else(|| self.limit / 4);
        ((h as f64) * 0.8) as u64
    }

    /// Total estimated request size before the reply.
    pub fn request_estimate(&self, history_tokens: usize) -> usize {
        self.system_tokens + self.tool_tokens + history_tokens + 256
    }

    /// True when the whole request (excluding the reply reserve) fits the
    /// window with the output reserve intact.
    pub fn request_fits(&self, history_tokens: usize) -> bool {
        self.request_estimate(history_tokens) + self.output_reserve <= self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Block, Message, Role};
    use serde_json::json;

    fn msg(role: Role, blocks: Vec<Block>) -> Message {
        Message::new(role, blocks)
    }

    // ---- Estimator: class-aware behavior ----

    #[test]
    fn cjk_counts_one_token_per_char() {
        // 10 CJK ideographs → 10 tokens (± rounding), not len/4.
        let s = "你好世界这是一个测试用例"; // 12 chars
        let est = estimate_tokens(s);
        assert!((8..=14).contains(&est), "CJK est {est} for {} chars", s.chars().count());
    }

    #[test]
    fn ascii_prose_is_about_len_over_four() {
        let s = "the quick brown fox jumps over the lazy dog again and again"; // 60 chars
        let est = estimate_tokens(s);
        assert!((10..=22).contains(&est), "prose est {est}");
    }

    #[test]
    fn json_is_denser_than_prose_per_char() {
        let json = r#"{"name":"context","tokens":123,"list":[1,2,3],"ok":true}"#;
        let prose = "this sentence has the same twenty something characters as above ok";
        let per_char_json = estimate_tokens(json) as f64 / json.chars().count() as f64;
        let per_char_prose = estimate_tokens(prose) as f64 / prose.chars().count() as f64;
        assert!(
            per_char_json > per_char_prose,
            "JSON {per_char_json:.2} tok/char should exceed prose {per_char_prose:.2}"
        );
    }

    #[test]
    fn vietnamese_is_in_a_sane_range() {
        // Vietnamese diacritics are Latin-extended — roughly 2-3 chars/token.
        let s = "Tiếng Việt là ngôn ngữ chính của ứng dụng BytwCode này";
        let est = estimate_tokens(s);
        let chars = s.chars().count();
        assert!(
            est * 2 <= chars && est * 5 >= chars,
            "vietnamese est {est} for {chars} chars is out of range"
        );
    }

    #[test]
    fn estimator_never_returns_zero() {
        assert_eq!(estimate_tokens(""), 1);
        assert_eq!(estimate_tokens(" "), 1);
    }

    // ---- Budget: reserve cap + insufficient-budget state ----

    #[test]
    fn reserve_is_capped_at_half_the_window() {
        // 8k window must not be starved by a 16k output reserve.
        let b = budget(8_000, 0, 0, "sys", &[]);
        assert!(b.output_reserve <= 4_000, "reserve {}", b.output_reserve);
        assert!(b.history.is_some());
    }

    #[test]
    fn tiny_window_reports_insufficient_budget() {
        // 1.2k window cannot fit even the fixed parts.
        let b = budget(1_200, 0, 0, "system prompt here", &[]);
        assert!(b.history.is_none(), "expected None, got {:?}", b.history);
    }

    #[test]
    fn tool_schemas_consume_budget() {
        let defs = vec![ToolDef {
            name: "bash".into(),
            description: "Run a shell command and return its output for the agent to read".into(),
            parameters: json!({"type": "object", "properties": {"command": {"type": "string"}}}),
        }];
        let with = budget(100_000, 0, 0, "system", &defs);
        let without = budget(100_000, 0, 0, "system", &[]);
        assert!(
            with.tool_tokens >= without.tool_tokens + 10,
            "schemas must count: {} vs {}",
            with.tool_tokens,
            without.tool_tokens
        );
        assert!(with.history < without.history);
    }

    #[test]
    fn thinking_budget_shares_the_output_reserve() {
        let b = budget(100_000, 0, 8_000, "s", &[]);
        assert!(b.output_reserve >= 8_000);
    }

    #[test]
    fn compact_threshold_is_80_percent_of_history() {
        let b = budget(100_000, 0, 0, "s", &[]);
        let h = b.history.unwrap();
        assert_eq!(b.compact_threshold(), ((h as f64) * 0.8) as u64);
    }

    #[test]
    fn request_fits_respects_output_reserve() {
        let b = budget(10_000, 4_000, 0, "s", &[]);
        assert!(b.request_fits(b.history.unwrap_or(0) / 2));
        // A history that eats into the reserve must not fit.
        let h = b.history.unwrap_or(0);
        assert!(!b.request_fits(h + 2_000));
    }

    // ---- Tool schema tokens ----

    #[test]
    fn schema_tokens_scale_with_tools() {
        let one = vec![ToolDef {
            name: "read".into(),
            description: "Read a file".into(),
            parameters: json!({"type": "object"}),
        }];
        let many: Vec<ToolDef> = (0..50)
            .map(|i| ToolDef {
                name: format!("tool_{i}"),
                description: "A tool description long enough to matter for the budget".into(),
                parameters: json!({"type": "object", "properties": {"x": {"type": "string"}}}),
            })
            .collect();
        assert!(tool_schema_tokens(&many) > tool_schema_tokens(&one) * 10);
    }
}

#[cfg(test)]
mod bench_tests {
    use super::*;
    use crate::agent::{fit_history, is_valid_start, message_tokens};
    use crate::compact::{is_clean_start, pick_cut};
    use crate::models::{Block, Message, Role};
    use std::time::Instant;

    fn user_text(id: &str, text: &str) -> Message {
        let mut m = Message::new(Role::User, vec![Block::text(text)]);
        m.id = id.into();
        m
    }

    fn turn(i: usize, tool_payload: &str) -> Vec<Message> {
        vec![
            user_text(&format!("u{i}"), &format!("step {i}: please inspect")),
            Message::new(
                Role::Assistant,
                vec![Block::ToolUse {
                    id: format!("t{i}"),
                    name: "read".into(),
                    input: serde_json::json!({"path": format!("src/f{i}.rs")}),
                }],
            ),
            Message::new(
                Role::User,
                vec![Block::ToolResult {
                    tool_use_id: format!("t{i}"),
                    content: tool_payload.into(),
                    is_error: false,
                }],
            ),
        ]
    }

    /// Scale: a 100+ turn session (300+ messages) still trims to budget and
    /// keeps a valid request start.
    #[test]
    fn scale_100_turns_trims_to_budget() {
        let mut messages: Vec<Message> = vec![user_text("goal", "build the payment module")];
        for i in 0..120 {
            messages.extend(turn(i, &"log line for the tool output; ".repeat(20)));
        }
        assert!(messages.len() >= 360);
        for budget in [8_000usize, 32_000, 128_000] {
            let (fit, fits) = fit_history(&messages, budget);
            assert!(fits, "budget {budget}");
            assert!(is_valid_start(&fit[0]), "budget {budget} must start on a user turn");
            let total: usize = fit.iter().map(message_tokens).sum();
            assert!(total <= budget, "budget {budget}, got {total}");
        }
    }

    /// Scale: 500 tool calls — tool-result payloads shrink, pairing stays
    /// valid, and the newest turns survive.
    #[test]
    fn scale_500_tool_calls() {
        let mut messages: Vec<Message> = vec![user_text("goal", "task")];
        for i in 0..500 {
            messages.extend(turn(i, &"x".repeat(400)));
        }
        let t0 = Instant::now();
        let (fit, fits) = fit_history(&messages, 32_000);
        let elapsed = t0.elapsed();
        assert!(fits);
        // Trimming must be fast — it runs every model step.
        assert!(elapsed.as_millis() < 2_000, "trim took {elapsed:?}");
        assert!(fit.len() < messages.len(), "some history must be dropped");
        // Every kept tool_result must have its tool_use counterpart somewhere
        // earlier (pairing invariant).
        let use_ids: std::collections::HashSet<&str> = fit
            .iter()
            .flat_map(|m| m.blocks.iter())
            .filter_map(|b| match b {
                Block::ToolUse { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        for m in &fit {
            for b in &m.blocks {
                if let Block::ToolResult { tool_use_id, .. } = b {
                    assert!(use_ids.contains(tool_use_id.as_str()), "orphan result {tool_use_id}");
                }
            }
        }
    }

    /// 100k-char tool result across the three realistic window sizes.
    #[test]
    fn tool_result_100k_chars_fits_all_windows() {
        let big = "z".repeat(100_000);
        for budget in [8_000usize, 32_000, 128_000] {
            let messages = vec![
                user_text("u1", "task"),
                Message::new(
                    Role::User,
                    vec![Block::ToolResult {
                        tool_use_id: "t1".into(),
                        content: big.clone(),
                        is_error: false,
                    }],
                ),
                user_text("u2", "continue"),
            ];
            let (fit, fits) = fit_history(&messages, budget);
            assert!(fits, "budget {budget}");
            assert!(fit.iter().any(|m| m.id == "u2"), "budget {budget}: newest turn lost");
            // Small windows must truncate (with a marker); a 128k window
            // legitimately keeps the 100k-char payload whole.
            let has_marker = fit.iter().any(|m| {
                m.blocks.iter().any(|b| match b {
                    Block::ToolResult { content, .. } => content.contains("chars omitted"),
                    _ => false,
                })
            });
            if budget <= 8_000 {
                let total: usize = fit.iter().map(crate::agent::message_tokens).sum();
                let ids: Vec<String> = fit.iter().map(|m| m.id.clone()).collect();
                assert!(
                    has_marker,
                    "budget {budget}: no truncation marker (fit {total} tokens, kept {ids:?})"
                );
            }
        }
    }

    /// Estimator sanity across languages/JSON — every class within 3x of the
    /// ASCII baseline, and monotone with content growth.
    #[test]
    fn estimator_error_bounds_multi_language() {
        let samples = [
            "plain english prose sentence for token estimation",
            "Tiếng Việt có dấu: ứng dụng BytwCode chạy tốt",
            "fn calculate_total(items: &[Item]) -> Result<u64, Error> { items.iter().map(|i| i.price).sum() }",
            r#"{"name":"bytw","tokens":1234,"nested":{"list":[1,2,3],"ok":true}}"#,
        ];
        for s in samples {
            let est = estimate_tokens(s);
            let ascii_baseline = s.chars().count() / 4;
            assert!(
                est >= ascii_baseline && est <= ascii_baseline * 3 + 4,
                "'{}' est {est} vs baseline {ascii_baseline}",
                &s[..s.len().min(24)]
            );
        }
        // Monotone: more content never estimates lower.
        assert!(estimate_tokens("short") <= estimate_tokens("short + more content here"));
    }

    /// Budget invariants across 8K / 32K / 128K windows.
    #[test]
    fn budget_invariants_8k_32k_128k() {
        let system = "You are BytwCode, an AI coding agent.".repeat(4);
        let defs: Vec<ToolDef> = (0..100)
            .map(|i| ToolDef {
                name: format!("mcp_tool_{i}"),
                description: "An MCP tool with a description long enough to cost real tokens in the request.".into(),
                parameters: serde_json::json!({"type":"object","properties":{"path":{"type":"string"},"mode":{"type":"string"}}}),
            })
            .collect();
        for limit in [8_000u32, 32_000, 128_000] {
            let b = budget(limit, 0, 0, &system, &defs);
            assert!(b.output_reserve <= b.limit / 2, "reserve cap at {limit}");
            if let Some(h) = b.history {
                assert!(h > 0 && h < b.limit, "history sane at {limit}: {h}");
                assert!(b.request_estimate(h) <= b.limit);
            } else {
                // 8k with 100 MCP tools may legitimately not fit — that must
                // be REPORTED, not silently forced.
                assert!(limit <= 32_000, "only tiny windows may be insufficient, {limit}");
            }
        }
    }

    /// Compaction on a long history: 2 full turns survive, summary replaces
    /// the rest — measured for token savings, not just "it ran".
    #[test]
    fn pick_cut_scales_and_saves() {
        let mut messages: Vec<Message> = vec![user_text("goal", "the original task")];
        for i in 0..200 {
            messages.extend(turn(i, &"payload ".repeat(50)));
        }
        let cut = pick_cut(&messages, 2);
        assert!(cut > 0, "must find a cut point");
        assert!(is_clean_start(&messages[cut]));
        let dropped: usize = messages[..cut].iter().map(crate::agent::message_tokens).sum();
        let kept: usize = messages[cut..].iter().map(crate::agent::message_tokens).sum();
        assert!(dropped > kept, "compaction must free the majority: {dropped} vs {kept}");
    }
}
