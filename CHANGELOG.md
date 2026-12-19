# Changelog

All notable changes to **BytwCode** — latest first.

> **Version format:** `v<semver> B<DDMMYY> beta` — semver stays until the owner
> bumps it; the build code updates automatically per release date.
> `B191226` = **B**ytw, day **19**, month **12**, year **2026**.

## v0.0.1 B191226 beta

### Highlights

- First public beta of the **BytwCode** desktop AI coding agent: a multi-step
  agent loop with a permission gate, todo tracking, checkpoints, resume after
  interruption, and parallel-session file-claim locks.
- **Bring your own model** — Claude, OpenAI, DeepSeek, Qwen, GLM, Gemini, Kimi,
  OpenRouter, Groq, Together, plus fully local **Ollama** and **LM Studio**,
  with one-click provider presets in Settings.
- **Detailed usage statistics** — totals, per-model and per-day breakdowns, and
  a per-request log with estimated cost.
- ChatGPT/Claude-style desktop UI with light/dark themes, full Vietnamese &
  English localization, and the hand-drawn **Bytw** brand.

### [Add]

- Message queueing: type and send while the agent is running — the running turn
  picks queued messages up between steps instead of blocking the composer.
- Diff view (+ / −, color-coded, size-capped) for edit / write / multi_edit
  tool calls inside tool cards.
- Usage & statistics panel: click the token chip for totals, by-model and
  by-day (UTC) tables, and the last 50 individual requests.
- 12 one-click provider presets (DeepSeek, Qwen DashScope, GLM Zhipu, Gemini,
  Kimi Moonshot, OpenRouter, Groq, Together, Ollama, LM Studio…).
- Feather-style stroke icon set across the whole UI; bilingual VI/EN labels.
- Context engine: model router (auto/smart), tree-sitter symbol index,
  compaction (`/compact`), slash commands, @-file mentions, image attachments
  (vision), journal-backed resume for interrupted tool calls.
- Orchestration: build / plan / review agents, subagent tasks, per-agent model
  choice, turn budget, verification pipeline.
- Safety: permission gate with per-session grants + revoke, checkpoints with
  restore, cross-session file-claim locks for parallel agents.
- In-app git panel: status, diff, commit, branch creation.
- MCP client, secrets store, auto-updater manifest on every release.

### [Change]

- Releases are now **published** (no more draft-only builds) and carry a date
  build code: `v0.0.1 B191226 beta` = Bytw + 19/12/2026. Semver is bumped only
  on request; the date code updates automatically per release date.
- Auto-release now checks published releases instead of drafts, so a stale
  draft never blocks the next build.

### [Fixed]

- TopBar encoding corruption (mojibake) and the unfinished feather-icon
  migration across components.
- Composer stays usable while the agent runs; only permission prompts and
  compaction lock it.
