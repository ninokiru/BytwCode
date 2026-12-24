# Changelog

All notable changes to **BytwCode** — latest first.

> **Version format:** `v<semver> B<DDMMYY>-<N> beta` — semver stays until the owner
> bumps it; the build code updates automatically per release date.
> `B201226-1` = **B**ytw, 20/12/2026, build #1. `N` increments per build of the same day.

## v0.0.1 B201226 beta — build 3+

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

- **Exact tokenizer tier** — Anthropic requests are measured with the real
  `count_tokens` endpoint (silent fallback to the estimator elsewhere); the
  final guard and the diagnostics bar use the exact number when available.
- **Priority-based history selection** — bulky tool results shrink BEFORE
  turns are dropped (logs are noise, decisions are not); the original task
  message / compaction summary is protected from trimming.
- **Structured compaction memory** — summaries follow a fixed section schema
  (Task & Goals / Decisions / Files Changed / Commands & Results / Errors /
  Next Steps / Key Facts) instead of free-form prose.
- **Context engine test suite** — unit tests for the estimator (CJK /
  Vietnamese / JSON density), budget math (reserve cap, insufficient state),
  turn-integrity of compaction cuts, paste clamping and tool-result
  shrinking; `cargo test` now runs in CI on Linux too.
- **Context engine review fixes** — (also: the shrink pass now covers the
  whole history from the first valid turn, so older tool results get shrunk
  instead of being dropped wholesale with their turn)
- **Context engine review fixes** — (also: the oversized-block clamp cap now
  scales with the history budget instead of a fixed 40k chars, so small
  windows still fit after clamping)
- **Context engine review fixes** — compaction now compares history tokens
  against the history budget (not the whole request, which compacted too
  early when system+tools were large); the exact tokenizer mirrors the real
  request (thinking blocks echoed when extended thinking is on); prepending
  the protected goal re-checks the budget instead of assuming it fits; repo
  map mtime uses millis (same-second edits no longer missed) and reindex
  failures are logged instead of swallowed.
- **Multi-project workspace** — a session can register several project
  folders (top-bar chips: add / switch primary / remove). Tools may touch
  any registered root; the workspace confinement check enforces all of them.
- **Composer & settings polish** — reasoning-effort picker uses English
  level names (Default/None/Low/Medium/High/Extra high/Max) and appears only
  for models whose resolved capabilities include reasoning; a fresh chat is
  created on every launch (yesterday's empty sessions are pruned); the whole
  52-icon set is redrawn on a consistent 24px grid; provider presets are
  popular-first with a search box and a "show more" expander; settings tabs
  are fully bilingual and the modal gets a modern card-based refresh.
- **UI rebuild on Tailwind CSS v4 + shadcn/ui + AI Elements** — styles.css
  (5,665 lines, 3 conflicting dark blocks) deleted; single token source in
  index.css with prefers-reduced-motion; 15 shadcn/ui primitives in
  components/ui; AI Elements (message, prompt-input, model-selector,
  reasoning, chain-of-thought, tool, confirmation, checkpoint, context,
  code-block); Chat split into Composer.tsx + RestoreToTurnModal.tsx;
  DiffDrawer+AgentWorkspace merged into a tabbed WorkspacePanel (Diff with
  unstaged/staged, Files, Agents with restore confirmation, localhost-only
  Preview); Settings moved to settings/ with a ProvidersTab (command
  popover for 100+ presets, capability switches); task_list_for_session
  command; i18n consolidation and localStorage bytw.* prefix.
- **Updater channel fix** — update checks now locate the manifest through
  the GitHub releases API (releases/latest 404s because every build is a
  prerelease on the beta channel), so auto-update actually resolves.
- **Fixed a startup UI crash (React #310)** — two hooks in the chat view
  ran after the no-session early return, so opening a session with saved
  history crashed the whole app. All chat hooks now run unconditionally.
- **First Inno release fixes** — ship Vietnamese.isl in installer assets
  (choco Inno Setup lacks unofficial translations), InitializeSetup returns
  Boolean per Inno 6 prototype, tauri signer receives the base64 key body
  (not a path), and the updater peels nested base64 layers from the
  signature field before minisign verification.
- **Orchestrator P0/P1 hardening** — dependencies must exist at register
  time (missing dep = task rejected with guidance), wait_for reports
  missing/failed/cancelled/timeout deps (a timed-out dependency can never
  let the dependent task race ahead), real per-task cancellation tokens
  (task_cancel stops the running subagent at the next model/tool boundary),
  semaphore-based worker slots (2/session) acquired with cancellation,
  cancelled counts as terminal in registry cleanup.
- **Restore to this turn** — every user message in the chat now has a
  hover action that previews exactly which files the agent changed during
  that turn (created-this-turn files marked for deletion) and rolls them
  back from pre-edit checkpoints newest-first. Messages now carry
  created_at for checkpoint-to-turn mapping.
- **Update confirm dialog** — the update banner and Settings panel now open
  a "What's new" popup showing version, tag, date and the release notes
  from latest.json before downloading.
- **Fixed eval pack** — 5 behavioral scenarios (single-file bug fix,
  fail-to-pass test, cross-file rename, impact_analysis-guided signature
  change, new module) against a seeded CommonJS fixture repo; grading is
  behavioral via verify.js writing VERIFIED (ALL OK), not text matching.
  Relative scenario cwd resolves against the scenarios folder.
- **Release signing is mandatory** — the sign step never skips and the
  manifest generation fails without a signature, matching the updater's
  reject-if-unsigned rule.
- **Inno Setup installer** — replaced the Tauri NSIS + MSI bundles with a
  single per-user Inno Setup 6 installer (no UAC, optional PATH entry +
  Explorer context menu, WebView2 runtime auto-install, silent
  close/restart during updates, uninstall keeps user data). The updater now
  runs entirely in Rust: check_update + download_and_install_update with
  URL allowlist, SHA-256 + minisign verification and the build tag baked in
  at compile time (BYTW_BUILD_TAG) so same-semver beta builds update
  correctly. Release assets shrink from 5 to 2 (setup.exe + latest.json).
- **agent.rs split** — the 3,000-line agent loop is now split by concern:
  loop_core.rs (run_turn), exec.rs (tool dispatch + ExecCtx + interactive
  tools), subagent.rs (task workers), permission.rs (gate + grants),
  locks.rs (cross-session file locks + busy guard), events.rs (emit);
  agent.rs keeps streaming/context-fit helpers and tests. Compile, clippy
  and all 36 unit tests pass unchanged.
- **Expansion round** — shared cross-platform shell module (shell.rs: cmd /C
  + CREATE_NO_WINDOW vs sh -c) used by hooks, jobs and MCP stdio servers;
  persistent MCP connection pool with crash detection + one-shot reconnect;
  mcp-serve --mcp-sandbox workspace flag; permission audit viewer and an
  eval-compare dashboard in Settings (read_audit_log command); README
  command/event counts synced.
- **Bug-fix round (code review)** — OpenAI usage no longer double-sent on
  [DONE]; multi-project reads no longer blocked by the TOCTOU recheck;
  mcp-serve returns proper JSON-RPC 2.0 top-level errors; tool hooks are
  cross-platform (sh on non-Windows) with a real 10s timeout + kill; LSP
  uri_to_path is per-platform; docs synchronized (command counts,
  fail-closed checkpoints, plaintext-fallback wording); audit log is now
  append-only with rotation; unused helper removed.
- **Phase-1 reliability hardening** — eval scenarios run in isolated git
  worktrees (never the real project), require a repo, cleanup errors are
  reported; worktree ops refuse dirty trees and report cleanup failures;
  LSP restarts crashed servers + Windows URI fix; auto-review is scoped to
  files touched this turn, bounded at 2 rounds, notes when no verification
  pipeline is configured; tool hooks; background subagents capped at 2
  concurrent per session (8 GB RAM friendly).
- **Evaluation harness** — Settings → Diagnostics: point at a folder of
  `*.json` scenarios (`name, prompt, cwd, timeout_secs, model, expect:
  files_exist / contains`), run them through real sessions, and get a
  pass/fail table with duration + token usage. Eval sessions are hidden
  and deleted afterwards.
- **Git worktree isolation for parallel agents** — `task` accepts
  `worktree: true`: the subagent runs in an isolated worktree
  (`branch bytw/task-<id>`), and on success the branch is merged back into
  the session cwd and the worktree removed; merge conflicts keep the
  worktree for inspection instead of touching the main checkout.
- **Agent Orchestrator** — the task tool now supports background subagents
  (`background: true` → returns a task id immediately) and dependencies
  (`depends_on: [...]` waits for other tasks before starting); new
  `task_result` / `task_list` tools read states and reports. Custom
  subagent types from .bytwcode/agents/ are accepted as `subagent_type`.
- **Bash sandbox (Codex-style)** — new `sandbox_mode` setting:
  **workspace** (default — network commands need a one-time `bash:network`
  grant, redirections outside the project are refused, commands run with a
  whitelisted environment inside a Windows Job Object so the whole process
  tree dies with the app), **strict** (all network refused), **off**.
- **Custom subagents** — drop `.bytwcode/agents/<name>.md` (frontmatter:
  description + tools; schema mirrors .claude/agents/) and the task tool can
  run `subagent_type: <name>` — no rebuild needed.
- **Permission presets** — one-click Read-only / Workspace / Full-auto in
  Settings (maps permission mode + bash allowlist + workspace confinement).
- **Compaction minimum-progress guard** — skips a compaction that would free
  less than ~10% of the window (no more wasteful summarizer round-trips).
- **Self-update polish** — the updater (auto-check at startup, signed
  downloads with progress, passive install + relaunch, Settings → Updates
  panel) now also re-checks every 6 hours while the app is open.
- **Integrated terminal** — a real PTY terminal docked under the chat
  (xterm.js + ConPTY): PowerShell/cmd in the project folder, base64-streamed
  output, resize-aware, whole tree killed with the app. Toggle from the top
  bar.
- **Verification Engine: auto-review pass** — after edits pass the checks,
  a reviewer subagent inspects the turn's diff (Settings toggle, off by
  default); blocking findings are fed back so the agent fixes them before
  the turn ends. Checks run the project's verification pipeline
  (quick/standard/full profiles or explicit commands).
- **AEAD vault (XChaCha20-Poly1305)** — the key fallback layer now seals
  every secret with authenticated encryption: random 192-bit nonce per write,
  the account name as AAD (swapping entries between accounts fails
  authentication), under a random 256-bit master key wrapped by DPAPI.
  Legacy DPAPI-per-account blobs migrate into the vault automatically.
  Argon2id joins when an optional user master-passphrase lands; release
  artifacts are already Ed25519-signed by the updater.
- **Encrypted key fallback (DPAPI)** — when the Windows Credential Manager
  is unavailable, API keys are encrypted with DPAPI (`CryptProtectData`,
  per-user) into `secrets.json` instead of being refused or written
  plaintext; plaintext keys from old settings files are migrated on load.
- **Release is now manual** — the owner cuts a release with "Run workflow"
  instead of every push building one; CI gates the code either way.
- **Release hardening (round 2)** — completeness is judged by the five
  REQUIRED asset names (latest.json, setup.exe + .sig, msi + .sig) instead
  of an asset count, so a failed build that uploaded 3-4 files can no longer
  masquerade as done; the summarizer request now fits the model's window
  (transcript + output caps derived from the context limit) and treats the
  transcript as untrusted data (no instruction-following from history).
- **Release hardening** — a failed build now deletes the empty release + tag
  it created, so one bad commit can no longer silently block all same-day
  rebuilds; clippy collapsible-if warnings in the OpenAI stream fixed.
- **Testing & benchmark suite** — scale tests for the context engine
  (100+ turn sessions, 500 tool calls, 100k-char tool results, 8K/32K/128K
  windows, multi-language estimation bounds, pairing invariants), tool
  integration tests (write/read/edit roundtrip, path-traversal rejection,
  atomic edit failure) — all in `cargo test`.
- **Security workflow** — CodeQL static analysis (JS/TS), RustSec advisory
  check on Cargo.lock, npm audit, PR dependency review (weekly + on push).
- **Nightly regression workflow** — full test suite in release mode every
  night on a clean machine, report stored as artifact for cross-version
  comparison.
- **Release validation** — the run now fails if any required asset
  (installer/signature/manifest) is missing after upload.
- **Extra CI checks** — BOM/invalid-UTF-8 scan and a tracked-files secret
  scan (AGENTS.md rules 3 & 10 enforced automatically).
- **Context diagnostics** — a slim bar above the conversation shows real
  per-step context usage (system prompt / tool schemas / conversation
  segments, % of the model's window, how many messages were trimmed) so it is
  visible WHY the agent trims or compacts.

- **Unified context budget** (new `context.rs`): one token estimator for all
  stages (class-aware: code/JSON denser than prose, CJK 1 token/char,
  Vietnamese ~2.2 chars/token), tool/MCP schemas and output/thinking reserve
  counted into the budget, model-aware limits everywhere.
- **Final request budget guard** — a request known to exceed the window is
  refused with an actionable message instead of being sent and rejected.
- **Correct auto-compaction** — triggers on the model's real window (not the
  settings value), keeps 2 full turns (tool-call/result pairs intact) instead
  of 4 raw messages, and reports a failed persist instead of claiming success.
- **Incremental repo map** — refreshed every turn via mtime-based reindex so
  it never goes stale after edits.
- Oversized single messages (giant pastes/tool inputs) are clamped head+tail
  during trimming; summarizer input capped to fit small-context models;
  skills index no longer duplicated in the system prompt.

- **Permission mode "Auto"** — auto-approves read-only work (reading files,
  grep, git status/diff/log, version checks) without asking; anything that
  writes, executes project code or mutates state still asks (Settings).
- **Project skills** — drop `.bytwcode/skills/<name>.md` playbooks and invoke
  them with `/name`; the agent is told they exist and can read them when a
  task matches.
- **Repo map** — a compact, aider-style map of files and their declarations
  (from the tree-sitter index) is injected into the system prompt so the agent
  orients faster in large codebases.
- **Session right-click menu** — rename, export the whole conversation as
  Markdown, and hide/unhide sessions in the sidebar.
- **System notifications** — OS-level toast when a permission or a question is
  waiting while the window is unfocused (plus turn errors).
- **Find in timeline (Ctrl+F)** — search messages, jump between matches with
  Enter/arrows, dim non-matching turns.
- **Background jobs** — `bash_bg` runs long shell work detached; the agent
  polls with `job_output`, blocks with `job_wait`, cancels with
  `job_cancel` (max 5 live jobs per session).
- **MCP server mode** — `bytwcode.exe mcp-serve` exposes BytwCode tools
  (read/write/edit/bash/glob/grep/list) over stdio JSON-RPC so other AI agents
  (Claude Code, dsh, opencode…) can drive them.
- **Real token usage** — provider-reported usage (Anthropic
  message_start/message_delta, OpenAI-compatible `include_usage`) replaces
  text-length estimates in the usage statistics.
- **Auto-compaction** — the turn loop summarizes older history automatically
  when the estimated prompt exceeds 80% of the context window.
- **Global grants** — "Always allow (global)" persists an approval across all
  sessions; revoke any time in Settings.
- **ask_user tool** — the agent can pause and ask the user a question
  (with choices) mid-run, answered in a modal.
- Ultra think level (64k thinking budget), 12 provider presets first-class,
  write-only API keys via the OS keyring, repeat-tool loop guard,
  deliverables summary after each turn, Linux clippy in CI.

### Historical (build 1–2)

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
