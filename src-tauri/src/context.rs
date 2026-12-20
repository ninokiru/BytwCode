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
