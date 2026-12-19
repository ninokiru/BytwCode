//! Model Router — picks the model per task class.
//!
//! Modes (Settings.router_mode):
//! - "manual": the user's selected model (default, no routing).
//! - "auto": classify the request and swap in the configured model for that
//!   class (fast / reasoning / code) at turn start. Routing happens once per
//!   turn — never mid-turn — so API cost cannot spike from mid-flight swaps.
//! - "smart": keep the user's model, but instruct the agent to verify its own
//!   edits with tester/reviewer subagents before finishing.

use crate::models::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskClass {
    Fast,
    Reasoning,
    Code,
}

impl TaskClass {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskClass::Fast => "fast",
            TaskClass::Reasoning => "reasoning",
            TaskClass::Code => "code",
        }
    }
}

/// Keyword classifier over the request text (EN + VI). Deliberately cheap —
/// this runs once per turn on the user's message, not on every step.
pub fn classify(text: &str) -> TaskClass {
    let t = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));

    // Architectural / review / complex-refactor work wants a reasoner.
    if has(&[
        "architecture", "kiến trúc", "design", "thiết kế", "plan", "kế hoạch", "roadmap",
        "security", "bảo mật", "audit", "threat", "refactor", "migrate", "nâng cấp",
        "optimize", "tối ưu", "bottleneck", "review", "risk", "trade-off", "tradeoff",
        "concurrency", "race condition", "thread safety",
    ]) {
        return TaskClass::Reasoning;
    }
    // Quick lookups / explanations should not burn a strong model.
    if has(&[
        "explain", "giải thích", "what does", "how does", "tại sao", "why does", "where is",
        "tìm file", "find file", "summarize", "tóm tắt", "what is", "là gì", "how to",
    ]) && !has(&["fix", "sửa lỗi", "implement", "viết", "thêm"])
    {
        return TaskClass::Fast;
    }
    // Everything else is coding work.
    TaskClass::Code
}

/// Resolves the "provider||model" entry to (provider, model) if both parts
/// exist in Settings (provider present, model listed — or provider has no
/// explicit model list).
fn resolve_entry(settings: &Settings, entry: &str) -> Option<(String, String)> {
    let (pname, mname) = entry.split_once("||")?;
    let pname = pname.trim();
    let mname = mname.trim();
    if pname.is_empty() || mname.is_empty() {
        return None;
    }
    let pcfg = settings.providers.iter().find(|p| p.name == pname)?;
    if !pcfg.models.is_empty() && !pcfg.models.iter().any(|m| m == mname) {
        return None;
    }
    Some((pname.to_string(), mname.to_string()))
}

/// Router decision for a turn: Some((provider, model, class)) when auto mode
/// has a configured model for the classified task, else None (keep selected).
pub fn pick(settings: &Settings, request: &str) -> Option<(String, String, TaskClass)> {
    if settings.router_mode != "auto" {
        return None;
    }
    let class = classify(request);
    let entry = match class {
        TaskClass::Fast => settings.router_fast.as_str(),
        TaskClass::Reasoning => settings.router_reasoning.as_str(),
        TaskClass::Code => settings.router_code.as_str(),
    };
    let entry = entry.trim();
    if entry.is_empty() {
        return None;
    }
    resolve_entry(settings, entry).map(|(p, m)| (p, m, class))
}

/// System-prompt addendum for smart mode.
pub const SMART_ADDENDUM: &str =
    "\n\nSmart mode is ON: after you finish code edits in this turn, spawn a `reviewer` subagent \
on the diff/files you changed to check for bugs and regressions, and a `tester` subagent to run \
the project's verification (only if the user granted bash). Fix anything they report before \
summarizing. Keep it proportionate — skip the review pass for trivial single-line changes.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_handles_unicode_vietnamese() {
        assert_eq!(classify("Kiểm tra BẢO MẬT dự án"), TaskClass::Reasoning);
        assert_eq!(classify("GIẢI THÍCH hàm này"), TaskClass::Fast);
        assert_eq!(classify("Sửa lỗi compile"), TaskClass::Code);
    }
}
