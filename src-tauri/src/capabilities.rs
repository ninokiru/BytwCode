//! Model capability registry.
//!
//! Built-in defaults are derived from the model name prefix (streaming, tool
//! calling, vision, reasoning, context window, max output). Every value can
//! be overridden per model in `<appData>/model_caps.json` — probe results and
//! manual knowledge both land there; manual override always wins.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ModelCaps {
    /// Accepts tool definitions and returns tool calls.
    #[serde(default = "default_true")]
    pub tools: bool,
    /// Accepts several tool calls in one assistant message.
    #[serde(default)]
    pub parallel_tools: bool,
    /// Accepts image input.
    #[serde(default)]
    pub vision: bool,
    /// Extended reasoning / thinking mode.
    #[serde(default)]
    pub reasoning: bool,
    /// Total context window in tokens (0 = unknown, use Settings default).
    #[serde(default)]
    pub context_window: u32,
    /// Max output tokens (0 = unknown, use provider default).
    #[serde(default)]
    pub max_output: u32,
}

fn default_true() -> bool {
    true
}

impl Default for ModelCaps {
    fn default() -> Self {
        ModelCaps {
            tools: true,
            parallel_tools: true,
            vision: false,
            reasoning: false,
            context_window: 0,
            max_output: 0,
        }
    }
}

/// const constructor so the builtin table can live in a `static`.
const fn caps(
    tools: bool,
    parallel_tools: bool,
    vision: bool,
    reasoning: bool,
    context_window: u32,
    max_output: u32,
) -> ModelCaps {
    ModelCaps { tools, parallel_tools, vision, reasoning, context_window, max_output }
}

/// (prefix, caps) — first matching prefix wins, checked case-insensitively.
static BUILTINS: &[(&str, ModelCaps)] = &[
    ("claude-opus-4", caps(true, true, true, true, 200_000, 32_000)),
    ("claude-sonnet-4", caps(true, true, true, true, 200_000, 64_000)),
    ("claude-haiku-4", caps(true, true, true, true, 200_000, 8_192)),
    ("claude-3-7-sonnet", caps(true, true, true, true, 200_000, 64_000)),
    ("claude-3-5-sonnet", caps(true, true, true, false, 200_000, 8_192)),
    ("claude-3-5-haiku", caps(true, true, true, false, 200_000, 8_192)),
    ("claude-3-opus", caps(true, true, true, false, 200_000, 4_096)),
    ("gpt-5", caps(true, true, true, true, 400_000, 128_000)),
    ("gpt-4.1", caps(true, true, true, false, 1_047_576, 32_768)),
    ("gpt-4o", caps(true, true, true, false, 128_000, 16_384)),
    ("o3", caps(true, true, true, true, 200_000, 100_000)),
    ("o4-mini", caps(true, true, true, true, 200_000, 100_000)),
    ("o1", caps(true, true, true, true, 200_000, 100_000)),
    ("deepseek-chat", caps(true, true, false, false, 128_000, 8_192)),
    ("deepseek-reasoner", caps(false, false, false, true, 128_000, 64_000)),
    ("gemini-2", caps(true, true, true, true, 1_000_000, 65_536)),
    ("gemini-3", caps(true, true, true, true, 1_000_000, 65_536)),
    ("qwen3", caps(true, true, false, true, 128_000, 32_768)),
    ("qwen2.5-coder", caps(true, true, false, false, 128_000, 8_192)),
    ("glm-4", caps(true, true, true, true, 128_000, 8_192)),
    ("kimi-k2", caps(true, true, false, false, 256_000, 8_192)),
    ("grok-4", caps(true, true, true, true, 256_000, 32_768)),
    ("llama-4", caps(true, true, true, false, 128_000, 8_192)),
    ("mistral-large", caps(true, true, false, false, 128_000, 8_192)),
];

/// User overrides: `{ "<model name>": ModelCaps }`.
fn overrides(app: &AppHandle) -> HashMap<String, ModelCaps> {
    let Some(dir) = app.path().app_data_dir().ok() else {
        return HashMap::new();
    };
    let raw = std::fs::read_to_string(dir.join("model_caps.json")).unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or_default()
}

/// Resolves capabilities for a model: exact user override → longest matching
/// builtin prefix → all-on default (never guesses capabilities off silently
/// for unknown models; the provider-level checkbox remains the hard gate).
pub fn resolve(app: &AppHandle, model: &str) -> ModelCaps {
    let ov = overrides(app);
    if let Some(c) = ov.get(model) {
        return *c;
    }
    let lower = model.to_ascii_lowercase();
    let mut best: Option<(usize, ModelCaps)> = None;
    for (prefix, caps) in BUILTINS {
        if lower.starts_with(prefix) {
            match best {
                Some((len, _)) if len >= prefix.len() => {}
                _ => best = Some((prefix.len(), *caps)),
            }
        }
    }
    best.map(|(_, c)| c).unwrap_or_default()
}
