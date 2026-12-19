# Nghiên cứu: auto-update · agent modes · chạy nhiều subagent

Tài liệu ghi lại các nguồn đã đọc và quyết định thiết kế đã áp vào BytwCode
(xem chi tiết triển khai ở [DESIGN.md §10](DESIGN.md#10-cập-nhật-tự-động-agent-mode--subagent)).

## 1. Auto-update — Tauri v2 updater

Nguồn:

- Tauri docs — Updater plugin: <https://v2.tauri.app/plugin/updater/>
- Tauri docs — Process plugin: <https://v2.tauri.app/plugin/process/>
- `tauri-apps/tauri-action` (`action.yml` + README): <https://github.com/tauri-apps/tauri-action>
- Type definitions local: `node_modules/@tauri-apps/plugin-updater/dist-js/index.d.ts`,
  `node_modules/@tauri-apps/plugin-process/dist-js/index.d.ts`

Điểm rút ra:

- Updater là plugin chính thức: `tauri-plugin-updater` + `tauri-plugin-process` (Rust) và
  `@tauri-apps/plugin-updater` + `@tauri-apps/plugin-process` (JS).
- Khoá ký sinh bằng `tauri signer generate` (CLI). **Public key** (minisign) đặt thẳng trong
  `tauri.conf.json` → `plugins.updater.pubkey` (không nhận đường dẫn file). **Private key**
  truyền lúc build qua env `TAURI_SIGNING_PRIVATE_KEY` (nội dung key hoặc đường dẫn) +
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` nếu có mật khẩu.
- `bundle.createUpdaterArtifacts: true` để lúc build sinh gói cập nhật + file `.sig`.
- `plugins.updater.endpoints` trỏ tới `latest.json` tĩnh:
  `https://github.com/ninokiru/BytwCode/releases/latest/download/latest.json`.
  Format: `{ version, notes, pub_date, platforms: { "windows-x86_64": { signature, url } } }`.
- Windows có `installMode`: `"passive"` (hiện tiến trình cài, không cần bấm Next) hoặc `"basicUi"`.
- API JS: `check()` → `Update | null`; `update.downloadAndInstall(cb)` với
  `cb` nhận `DownloadEvent`:
  `{event:'Started', data:{contentLength?}}` → `{event:'Progress', data:{chunkLength}}` →
  `{event:'Finished'}`; sau đó `relaunch()` từ `@tauri-apps/plugin-process`.
  `Update` là một `Resource` — nên gọi `close()` nếu không cài.
- Capability cần `"updater:default"` và `"process:default"`.
- `tauri-action` có input `uploadUpdaterJson` (default `true`) và `updaterJsonPreferNsis`
  (default `false`) — bật lên để `latest.json` trỏ vào file NSIS `setup.exe`, khớp `installMode: "passive"`.
- Endpoint `/releases/latest/download/...` chỉ phân giải release đã **publish**, không phải
  draft/prerelease → release đang `releaseDraft: true` phải bấm Publish thì client mới thấy.

Đã áp dụng: `Cargo.toml`, `lib.rs`, `capabilities/default.json`, `tauri.conf.json`,
`.github/workflows/release.yml`, `src/store.ts` (`checkUpdate`/`installUpdate`),
`src/components/UpdateUI.tsx` (banner + panel trong Settings), `src/i18n.ts`, `src/styles.css`.

## 2. Agent modes — opencode

Nguồn: <https://opencode.ai/docs/agents/>

Điểm rút ra:

- Có 2 loại agent: **primary** (người dùng chọn để điều khiển session) và **subagent**
  (được gọi từ trong session khác, không nói chuyện trực tiếp với người dùng).
- Built-in: `build` (primary, mặc định, đủ tool kể cả gọi subagent), `plan` (primary,
  read-only — không edit, không chạy lệnh), `general` (subagent đa dụng), `explore`
  (subagent read-only chuyên tìm kiếm).
- Mỗi agent có: `description`, `mode`, `model`, `prompt`, `permissions`/tools, `steps`.
- Subagent chạy trong **context riêng**, trả kết quả về cho agent gọi nó.

Đã áp dụng: `src-tauri/src/agents.rs` (`build`, `plan`, `general`, `explore`),
`tools::definitions_for()` lọc tool theo allowlist, `agent` param trên `send_message`,
picker ở `TopBar.tsx`, `list_agents` command.

## 3. Subagent & song song — Claude Code

Nguồn: <https://code.claude.com/docs/en/sub-agents> (từ `docs.claude.com/en/docs/claude-code/sub-agents`)

Điểm rút ra:

- Subagent có **context window riêng**, system prompt riêng, tool riêng, permission riêng;
  kết quả trả về dạng tóm tắt nên không làm phình hội thoại chính.
- Giao việc bằng mô tả đầy đủ (self-contained) vì subagent không thấy lịch sử chat.
- Nhiều subagent độc lập có thể chạy **song song** trong cùng một lượt gọi.

Đã áp dụng:

- Tool `task` (`description`, `prompt`, `subagent_type`) trong `tools/mod.rs`.
- `run_task()` trong `agent.rs`: vòng lặp riêng (24 step), system prompt riêng, tool riêng,
  không hỏi permission (tool gated chỉ chạy khi session đã grant — tránh xung đột modal).
- Event `agent://task-progress` cho text + dòng hoạt động tool → hiện live trong ToolCard.
- Các tool không gated liền nhau (read/glob/grep/list/fetch/todo_write/task) trong một assistant message chạy
  đồng thời bằng `join_all`; tool gated vẫn tuần tự sau permission gate.

## 4. Tools mở rộng & hỗ trợ model lớn

Nguồn tham khảo:

- opencode tools: <https://opencode.ai/docs/tools/> (read có offset/limit, list, grep, glob, edit/write/multiedit, bash, task, todowrite, webfetch)
- Claude Code tools: <https://code.claude.com/docs/en/settings#tools-available-to-claude> (Read/Glob/Grep/LS/WebFetch/TodoWrite/Task…)
- Anthropic prompt caching: <https://docs.anthropic.com/en/docs/build-with-claude/prompt-caching>
  (`cache_control: {"type":"ephemeral"}`, tối đa 4 breakpoint)
- Anthropic extended thinking (`thinking_delta`): <https://docs.anthropic.com/en/docs/build-with-claude/extended-thinking>
- OpenAI `max_completion_tokens` (thay `max_tokens` cho họ reasoning): <https://platform.openai.com/docs/api-reference/chat/create>
- DeepSeek reasoning stream `reasoning_content` / OpenRouter `reasoning`: <https://api-docs.deepseek.com/>

Đã áp dụng:

- Tool mới: `list`, `fetch` (`tools/net.rs`), `multi_edit` (stage trong bộ nhớ, lỗi 1 edit →
  không ghi file nào), `todo_write` (session.todos, `agent://todos`). `read` thêm
  `offset`/`limit`; `grep` thêm `path`. Gating nhận `multi_edit`.
- `Settings.max_tokens` + `Settings.context_limit` (UI trong SettingsModal, i18n vi/en).
- `agent.rs`: `fit_history()` cắt lượt cũ theo ngân sách token ước lượng (~4 chars/token),
  luôn bắt đầu bằng lượt user hợp lệ; `compact_tool_results()` rút gọn tool_result lớn
  (giữ đầu + cuối). Subagent dùng cùng ngân sách.
- `providers/anthropic.rs`: `max_tokens` cấu hình được (auto 16384), prompt caching 3
  breakpoint (system, tool cuối, block cuối message cuối), parse `thinking_delta`.
- `providers/openai.rs`: chọn `max_completion_tokens` cho `o1*/o3*/o4*/gpt-5*`, còn lại
  `max_tokens`; bỏ trường khi 0; parse `reasoning_content`/`reasoning` → `ReasoningDelta`.
- UI: `<details class="reasoning">` trong bong bóng chat (Chat.tsx), `.todo-bar` phía trên
  chat, icon + summary cho tool mới trong ToolCard, CSS tương ứng.

## 5. Ghi chú kiểm chứng

- Frontend: `npm run build` (`tsc && vite build`) pass sau thay đổi.
- Rust: máy dev không có `cargo` — biên dịch/clippy chạy trên GitHub Actions
  (`cargo clippy --all-targets --keep-going`, windows-latest).
- Khoá ký updater đã sinh local tại `%USERPROFILE%\.tauri\bytwcode.key(.pub)`;
  private key không nằm trong repo. Cần thêm secret `TAURI_SIGNING_PRIVATE_KEY`
  (nội dung file `bytwcode.key`) vào GitHub repo trước khi push tag release.
