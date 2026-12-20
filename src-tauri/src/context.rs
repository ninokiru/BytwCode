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
