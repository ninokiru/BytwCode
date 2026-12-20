# Changelog

All notable changes to **BytwCode** — latest first.

> **Version format:** `v<semver> B<DDMMYY>-<N> beta` — semver stays until the owner
> bumps it; the build code updates automatically per release date.
> `B201226-1` = **B**ytw, 20/12/2026, build #1. `N` increments per build of the same day.

## v0.0.1 B201226 beta

### Highlights

- **Full UI redesign (owner-crafted):** flat white/black theme, Inter typography
  (bundled offline), custom searchable model picker, per-theme brand mark, and a
  feather-style icon set across the whole app.
- First public beta of the **BytwCode** desktop AI coding agent: a multi-step
  agent loop with a permission gate, todo tracking, checkpoints, resume after
  interruption, and parallel-session file-claim locks.
- **Bring your own model** — Claude, OpenAI, DeepSeek, Qwen, GLM, Gemini, Kimi,
  OpenRouter, Groq, Together, plus fully local **Ollama** and **LM Studio**,
  with one-click provider presets in Settings.
- **Detailed usage statistics** — totals, per-model and per-day breakdowns, and
  a per-request log with estimated cost.
- Hardened rendering: error boundary + global error capture mean a crash shows
  a message instead of a blank window.

### [Add]

- Message queueing: type and send while the agent is running — the running turn
  picks queued messages up between steps instead of blocking the composer.
- Diff view (+ / −, color-coded, size-capped) for edit / write / multi_edit
  tool calls inside tool cards.
- **New chat starts instantly** — no folder picker required; the working
  directory defaults to the last used project and can be changed any time from
  the top bar (opencode-style).
- Searchable model picker dropdown (provider-grouped, type to filter).
- 12 one-click provider presets (DeepSeek, Qwen DashScope, GLM Zhipu, Gemini,
  Kimi Moonshot, OpenRouter, Groq, Together, Ollama, LM Studio…).
- Context engine: model router (auto/smart), tree-sitter symbol index,
  compaction (`/compact`), slash commands, @-file mentions, image attachments
  (vision), journal-backed resume for interrupted tool calls.
- Orchestration: build / plan / review agents, subagent tasks, per-agent model
  choice, turn budget, verification pipeline.
- Safety: permission gate with per-session grants + revoke, checkpoints with
  restore, cross-session file-claim locks for parallel agents.
- In-app git panel: status, diff, commit, branch creation.
- MCP client, secrets store, auto-updater manifest on every release.
- `utils/diagnostics.ts` global error capture + `ErrorBoundary` component.

### [Fixed]

- **White screen on session load** — React #310 (hooks after an early return in
  the Chat component); all hooks now run unconditionally.
- TopBar encoding corruption (mojibake) and the unfinished feather-icon
  migration across components.
- Release pipeline: `shell: bash` for the date/notes steps on Windows runners;
  releases publish non-draft with date-coded tags (`v<semver>-B<DDMMYY>-beta`);
  the skip check is date-aware, so older releases never block a fresh build.

### [Change]

- Version scheme: semver stays `0.0.1` until the owner bumps it; the build code
  `B<DDMMYY>` updates automatically per release date (B201226 = 20/12/2026).
- Releases publish non-draft and are marked beta/prerelease.
- Icon set extended: sidebar, plus, eye/eye-off, check, copy, sparkles, chevron.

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
