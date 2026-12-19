# BytwCode — Thiết kế hệ thống

> Desktop AI coding agent — lấy cảm hứng kiến trúc từ [opencode](https://github.com/anomalyco/opencode),
> viết lại bằng **Rust + TypeScript**, UI **desktop app**.

## 1. Nguyên tắc kiến trúc (bài học từ opencode)

> *"A server that happens to have a terminal attached."*

- **Core (bộ não)** tách biệt hoàn toàn khỏi **UI**. UI chỉ là một client.
- Toàn bộ trạng thái agent nằm trong Core; UI render từ **event stream**.
- Mọi capability của agent là một **tool** có schema — LLM quyết định gọi tool nào.

Áp dụng vào desktop app: Core là tiến trình Rust bên trong app (Tauri backend),
UI là webview React. Giao tiếp qua IPC của Tauri (commands + events) — cùng bản chất
client/server của opencode nhưng gọn hơn cho desktop.

## 2. Stack

| Layer | Công nghệ | Ghi chú |
|---|---|---|
| Core | **Rust** (tokio, reqwest+rustls, serde) | Agent loop, tools, providers, storage |
| Bridge | **Tauri 2 IPC** | Commands (UI→Core), Events (Core→UI) |
| UI | **React 18 + TypeScript + Vite** | zustand, react-markdown |
| Build | **GitHub Actions** | Không cần Rust/MSVC trên máy dev |
| Storage | JSON files trong appData (v1) → SQLite (v2) | Session, settings |

## 3. Sơ đồ tổng thể

```
┌────────────────────────────── Tauri App ──────────────────────────────┐
│                                                                       │
│  ┌─────────── UI (React/TS, webview) ──────────┐                      │
│  │  Sidebar (sessions)  Chat thread  Composer  │                      │
│  │  TopBar: model picker · cwd · status        │                      │
│  │  Modals: Permissions · Settings (providers) │                      │
│  └───────▲─────────────────────────┬───────────┘                      │
│          │ events                  │ commands                         │
│  ┌───────┴─────────────────────────▼───────────┐                      │
│  │              CORE (Rust)                    │                      │
│  │  ┌─────────┐ ┌──────────┐ ┌──────────────┐  │                      │
│  │  │ Agent   │→│ Providers│→│ LLM APIs     │  │──▶ Internet          │
│  │  │ loop    │ │ (adapter)│ │              │  │                      │
│  │  └──┬──────┘ └──────────┘ └──────────────┘  │                      │
│  │     │ tool calls                             │                      │
│  │  ┌──▼──────┐ ┌──────────┐ ┌──────────────┐  │                      │
│  │  │ Tools   │ │ Perms    │ │ Storage      │  │                      │
│  │  │ 6 built-in │ gate   │ │ sessions/    │  │──▶ Disk              │
│  │  └─────────┘ └──────────┘ └──────────────┘  │                      │
│  └─────────────────────────────────────────────┘                      │
└───────────────────────────────────────────────────────────────────────┘
```

## 4. Core (Rust) — module layout

```
src-tauri/src/
├── main.rs / lib.rs      Tauri builder, state, đăng ký commands
├── models.rs             Session, Message, Block, ProviderConfig, Settings
├── store.rs              Đọc/ghi JSON trong appData (atomic write)
├── agents.rs             Agent profiles: primary (build, plan) + subagent (general, explore)
├── agent.rs              AGENT LOOP — trái tim của app (+ task tool, subagent song song)
├── providers/
│   ├── mod.rs            enum ProviderKind + dispatch, StreamEvent chung
│   ├── anthropic.rs      Messages API + SSE (tool_use, input_json_delta…)
│   └── openai.rs         OpenAI-compatible + SSE (dùng cho custom API)
├── tools/
│   ├── mod.rs            Đăng ký tool, JSON schema, execute(), permission tier
│   ├── fs.rs             read (offset/limit) · write · edit · multi_edit · list · glob · grep
│   ├── net.rs            fetch (GET http/https, HTML → text)
│   └── bash.rs           bash (cmd/PS trên Windows, sh trên Unix)
└── commands.rs           Các Tauri command expose ra UI
```

### 4.1 Data model (provider-agnostic)

```rust
enum Role { User, Assistant }

struct Message { id: Uuid, role: Role, blocks: Vec<Block> }

enum Block {
    Text { text: String },
    ToolUse { id: String, name: String, input: serde_json::Value },
    ToolResult { tool_use_id: String, content: String, is_error: bool },
}
```

Model trung gian này map được sang cả Anthropic lẫn OpenAI — thêm provider mới
chỉ là viết 1 adapter chuyển đổi.

### 4.2 Agent loop

```
send_message(session, text)
 └─ spawn tokio task (1 task / turn, cancellable)
     └─ LOOP:
         1. Lấy lịch sử session → dựng request (system + messages + tool schemas)
         2. Gọi provider.stream() → SSE
         3. Emit event token/tool realtime → UI
         4. Gom blocks thành assistant message → lưu
         5. Không có tool_use? → STOP (turn xong)
         6. Thực thi tool_use (theo agent profile đang chọn):
              - Gated (write/edit/multi_edit/bash): chạy tuần tự, chờ UI duyệt
              - Không gated (read/glob/grep/list/fetch/todo_write/task): gom thành batch,
                chạy SONG SONG (join_all, kết quả giữ đúng thứ tự gọi)
              - task: chạy subagent với context riêng (xem §10)
              - todo_write: ghi session.todos, emit `agent://todos`, trả checklist
         7. Reload session từ disk (todo_write có thể vừa ghi) → append tool_results → quay lại bước 1
```

- **Ngân sách context:** trước mỗi request, `fit_history()` cắt bớt lượt cũ nhất để
  history vừa `Settings.context_limit` (trừ đi phần dành cho output + system prompt);
  nếu vẫn quá (vd. 1 tool result khổng lồ) → `compact_tool_results()` cắt bớt payload
  của tool_result (giữ đầu + cuối). History luôn bắt đầu bằng một lượt user hợp lệ.
  Subagent dùng cùng ngân sách.

- **Agent mode:** mỗi turn nhận `agent` (build | plan) → system prompt + danh sách
  tool bị lọc theo `agents::AgentDef`. `plan` không có write/edit/bash nên không
  thể sửa file kể cả khi model "bịa" tên tool (exec_tool chặn theo allowlist).
- **Huỷ turn:** mỗi turn có cờ cancel; check ở đầu vòng lặp và giữa lúc stream
  (`tokio::select!` với sleep 250ms nên cancel có tác dụng cả khi provider đang im).
- **Lỗi provider:** emit event error, turn dừng, lịch sử giữ nguyên để retry.

### 4.3 Providers — "tất cả provider + custom API"

Chỉ cần **2 adapter** là phủ gần như toàn bộ thị trường:

| Adapter | Dùng cho |
|---|---|
| `anthropic` | Claude (API gốc, hỗ trợ đầy đủ tool use + streaming) |
| `openai-compatible` | OpenAI · OpenRouter · Groq · DeepSeek · Mistral · Gemini (OpenAI-compat endpoint) · Ollama · LM Studio · vLLM · **API riêng của user** |

Cấu hình 1 provider = `{ name, kind, base_url, api_key, models[] }`.
Custom API chỉ là `openai-compatible` với base_url riêng → zero code mới.

Streaming: reqwest `bytes_stream` + parser SSE tự viết (~100 dòng), chuẩn hoá
thành `StreamEvent { TextDelta | ReasoningDelta | ToolUseStart | ToolUseDelta | ToolUseEnd | Done | Error }`.

- **`max_tokens`:** từ `Settings.max_tokens` (0 = auto). Anthropic: mặc định 16384,
  luôn gửi `max_tokens`. OpenAI-compatible: 0 → bỏ hẳn trường (server tự chọn);
  >0 → họ model reasoning (`o1*`/`o3*`/`o4*`/`gpt-5*`) nhận `max_completion_tokens`,
  còn lại nhận `max_tokens`.
- **Anthropic prompt caching:** gắn `cache_control: {type:"ephemeral"}` cho system
  block, tool cuối cùng và block cuối của message cuối (3/4 breakpoint) → các bước
  agent-loop đọc lại history từ cache thay vì trả full input price/latency.
- **Reasoning stream:** Anthropic `thinking_delta` và OpenAI-compatible
  `reasoning_content` / `reasoning` (DeepSeek, Qwen, Kimi, OpenRouter) → event
  `agent://reasoning`, hiện trong `<details class="reasoning">` ở bong bóng chat
  (không lưu vào message).

### 4.4 Tools — bộ tool đầy đủ

| Tool | Tier | Mô tả |
|---|---|---|
| `read` | safe | Đọc file, đánh số dòng; hỗ trợ `offset`/`limit` (1-based, mặc định 2000 dòng, tối đa 5000) để đọc file lớn theo trang; cap 256KB |
| `glob` | safe | Tìm file theo pattern (`**/*.rs`), cap 200 kết quả, skip `.git`/`node_modules` |
| `grep` | safe | Regex trong tree (hoặc trong `path`), trả `file:line:text`, lọc theo `include`, cap 200 match |
| `list` | safe | Liệt kê thư mục (dir trước với `/`, rồi file), cap 400 entry |
| `fetch` | safe | GET http(s) URL → text (HTML tách script/style/tag, giải entities); cap 1 MiB body |
| `todo_write` | safe | Ghi `session.todos[]` (content, status, priority) — kế hoạch việc nhiều bước; tối đa 1 item `in_progress` |
| `write` | **gated** | Ghi/tạo file |
| `edit` | **gated** | Thay chuỗi exactly-once (old_string phải duy nhất), `replace_all` khi cần |
| `multi_edit` | **gated** | Nhiều edit trong 1 call — stage toàn bộ trong bộ nhớ, 1 edit lỗi thì **không file nào bị ghi** |
| `bash` | **gated** | Chạy lệnh, timeout 120s (tối đa 600), cap output, ẩn window trên Windows |
| `task` | safe | Giao việc cho subagent (`explore` read-only · `general` đa bước) — context riêng, xem §10 |

Schema khai báo bằng JSON Schema (đúng chuẩn cả 2 loại API yêu cầu). Mỗi agent
profile chỉ thấy các tool trong allowlist của nó (`tools::definitions_for`), và
`exec_tool` ép lại allowlist lúc chạy.

### 4.5 Permissions

- UI nhận `permission-request {id, tool, input, scoped}` → modal: **Approve once ·
  Always allow this command/path (scoped) · Always allow tool (wide) · Deny**; với
  `auto-check` nút scoped là "Trust this project's check command".
- `respond_permission(id, approve, always, scoped?)` → resolve channel agent đang chờ.
- Grant lưu trong `Session.grants: Vec<String>`: tên tool (`bash` = cả tool) hoặc key
  theo phạm vi `bash::<cmd đã chuẩn hoá>`, `write::<abs path>`, `edit::<abs path>`,
  `multi_edit::<paths>`, `auto-check` → `Settings.trusted_projects`.
- Lệnh `bash` phá hoại (`is_destructive`: `rm -rf`, `del /f /s`, `format`, `shutdown`,
  `bcdedit`, `Remove-Item -Recurse`, `git push --force`…) **luôn hỏi lại** dù đã có
  wide grant `bash`; subagent không được chạy lệnh phá hoại.
- `Settings.command_blocklist`: chuỗi con (không phân biệt hoa thường) — lệnh khớp bị
  từ chối trước khi hỏi quyền và trước auto-check.
- Grant kiểm tra lại từ disk (`fresh_grants`) nên revoke có hiệu lực giữa các bước;
  `revoke_grant(session_id, grant?)` xoá 1 key hoặc toàn bộ grant của session.
- Workspace: `read/write/edit/multi_edit/glob/grep/list` bị giới hạn trong cwd session
  (canonicalize + chặn `..`/symlink escape) trừ khi bật `allow_outside_workspace`.
- MCP server có `trusted: bool` (mặc định false): tool không được expose/khi chưa tick
  Trust trong Settings; `call_tool` cũng từ chối server untrusted.

### 4.6 Lưu trữ

```
appData/bytwcode/
├── settings.json      providers (không chứa api_key nếu keyring nhận được), default model,
│                      max_tokens, context_limit, mcp_servers, command_blocklist,
│                      allow_outside_workspace, trusted_projects
└── sessions/
    └── <id>.json      { id, title, cwd, created_at, messages[], grants[], todos[] }
```

Ghi atomic (tmp + rename). API key (`ProviderConfig.api_key`, `search_api_key`) lưu
trong OS credential store qua `keyring` crate (`src-tauri/src/secrets.rs`, Windows
Credential Manager, service `BytwCode`) — JSON chỉ giữ key khi keyring không khả dụng;
`load_settings` tự migrate key plaintext cũ vào keyring rồi ghi lại file. v2 migrate
sang SQLite khi cần tìm kiếm/đa device.

## 5. Bridge — IPC contract

**Commands (UI → Core):** `create_session(cwd)` · `list_sessions` · `get_session(id)`
· `send_message(session_id, text, provider?, model?, agent?)` · `cancel_turn(session_id)`
· `respond_permission(id, approve, always, scoped?)` · `revoke_grant(session_id, grant?)`
· `get_settings` · `save_settings(s)` · `list_agents` · `pick_folder` (dialog plugin)

**Events (Core → UI), prefix `agent://`:**
`token {session, delta}` · `tool-start/{tool-end} {session, …}`
· `task-progress {session, id, delta}` (text + hoạt động của subagent, `id` = tool_use id của `task`)
· `reasoning {session, delta}` (reasoning stream của model chính; subagent gắn thêm `id` để UI bỏ qua)
· `todos {session, todos[]}` (sau mỗi lần `todo_write`)
· `message-complete {session, message}` · `status {session, state}`
· `permission-request {…}` · `error {session, message}`

UI không bao giờ đọc file hệ thống trực tiếp — mọi thứ qua Core.

## 6. UI (React/TS)

- **3 cột:** Sidebar session · Thread chat · (bottom) Composer
- **TopBar:** picker model (group theo provider) · cwd badge · trạng thái turn · nút Stop
- **Message:** markdown (GFM), code block có nút copy; tool call = card thu gọn
  (icon + tên + input tóm tắt → mở ra thấy output)
- **Streaming:** zustand store nghe event, append delta vào block cuối
- **Theme:** dark "terminal-luxe" — CSS variables, mono font cho code, accent xanh lục
- **Settings modal:** CRUD providers, test connection, chọn model mặc định

## 7. Build & Release — GitHub Actions

Máy dev không cần Rust. CI làm hết:

| Workflow | Trigger | Việc |
|---|---|---|
| `ci.yml` | push / PR | `tsc + vite build` (frontend) · `cargo clippy --all-targets` (Rust, có cache) |
| `release.yml` | tag `v*` hoặc tay | `tauri-action` build → **NSIS `.exe` + MSI** + `.sig` + `latest.json` → GitHub Release (draft) |

- Windows-first (máy user là Windows). Matrix macOS/Linux thêm ở M4.
- Code signing: để sau (chưa có cert) — SmartScreen sẽ cảnh báo, chấp nhận ở giai đoạn đầu.
- Updater signing (khác code signing): bắt buộc — xem §10.1.

## 8. Bảo mật & giới hạn

- API key lưu OS keyring (`keyring` crate, Windows Credential Manager) qua `secrets.rs`;
  `settings.json` chỉ còn key khi keyring không ghi được (fallback, không mất key).
- `bash` chạy trong cwd của session, không sandbox (desktop app local, user là owner máy);
  giảm thiểu: `command_blocklist` trong Settings, heuristic `is_destructive` buộc hỏi lại
  dù đã grant `bash`, subagent không chạy được lệnh phá hoại, timeout clamp 1–600s.
- Công cụ file bị giới hạn trong workspace (canonicalize, chặn `..`/absolute trong glob);
  muốn đọc/ghi ngoài phải bật `allow_outside_workspace`.
- Quyền theo phạm vi (scoped grant) + revoke; grant "wide" cả tool được cảnh báo trong modal.
- MCP stdio server phải được tick `trusted` mới expose tool; cảnh báo server chạy lệnh local.
- `check_command` của dự án chỉ tự chạy khi project nằm trong `trusted_projects`.
- CSP đặt trong `tauri.conf.json` (`default-src 'self'`, `object-src 'none'`, `frame-ancestors 'none'`;
  devCsp mở thêm `localhost:1420` cho Vite HMR).
- Cap mọi output của tool (tránh nuốt context), cap tokens lịch sử (cắt tool result cũ nhất trước).

## 9. Sau MVP (backlog có chủ đích)

Diff viewer cho edit · ~~MCP client~~ (đã có §10.5) · ~~subagents (`@general`)~~ (đã có §10.2) ·
plugin system · ~~auto-update (tauri updater)~~ (đã có §10.1) · sync multi-device ·
SQLite · multi-platform builds · ký số · ~~nén lịch sử hội thoại dài~~ (trim cửa sổ +
compact tool_result §4.2/§10.4 + tóm tắt bằng LLM `/compact` §10.5) ·
retry provider có backoff (Anthropic retry 400 max_tokens/thinking đã có) ·
~~`web_search` (cần API key riêng)~~ (đã có §10.5) · LSP/diagnostics.

## 10. Cập nhật tự động, Agent mode & Subagent

Nguồn tham khảo + quyết định: [docs/RESEARCH.md](RESEARCH.md).

### 10.1 Auto-update (Tauri updater plugin)

- **Plugin:** `tauri-plugin-updater` + `tauri-plugin-process` (Rust, `lib.rs`) và
  `@tauri-apps/plugin-updater` + `@tauri-apps/plugin-process` (JS).
- **Config** (`tauri.conf.json`): `bundle.createUpdaterArtifacts: true`,
  `plugins.updater.{ pubkey, endpoints, windows.installMode: "passive" }`.
  Capability: `updater:default`, `process:default`.
- **Khoá ký:** sinh bằng `npx tauri signer generate -w %USERPROFILE%\.tauri\bytwcode.key --ci`.
  - Public key (minisign) nằm thẳng trong `tauri.conf.json` (`pubkey`).
  - Private key **không bao giờ** vào repo — lưu local `~/.tauri/bytwcode.key` và
    GitHub secret `TAURI_SIGNING_PRIVATE_KEY` (workflow đọc qua env).
  - Nếu sau này đặt mật khẩu cho key → thêm secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
- **Phát hành:** bump `version` trong `src-tauri/tauri.conf.json` (và `Cargo.toml` / `package.json`
  cho khớp), push tag `v<version>`. `release.yml` build, ký `.sig`, tạo `latest.json`
  (`uploadUpdaterJson: true`, `updaterJsonPreferNsis: true` vì NSIS hơn MSI cho passive mode).
  Endpoint: `https://github.com/ninokiru/BytwCode/releases/latest/download/latest.json`.
  **Lưu ý:** Release đang để `releaseDraft: true` — phải bấm *Publish* thì `/releases/latest`
  mới thấy; app cũ sẽ chỉ thấy bản mới sau khi release được publish (không phải draft/prerelease).
- **Luồng trong app** (`src/store.ts` → `UpdateUI.tsx`):
  1. `init()` gọi `checkUpdate()` im lặng (chỉ khi `__TAURI_INTERNALS__` tồn tại — bản dev browser
     nhận phase `unsupported`).
  2. `check()` → có bản mới: `update = { phase: "available", version, currentVersion, notes, date }`
     → hiện `UpdateBanner` phía trên chat + mục trong Settings.
  3. `installUpdate()` → `update.downloadAndInstall(cb)`:
     `Started` (contentLength) → `Progress` (chunkLength, cộng dồn %) → `Finished` → `phase: "ready"`.
  4. `relaunch()` (`@tauri-apps/plugin-process`). Windows: installer passive được bật và app thoát;
     macOS/Linux: relaunch để chạy bản mới.
- **Kiểm tra chữ ký:** plugin từ chối gói cập nhật nếu chữ ký không khớp `pubkey` → an toàn
  trước MITM/khoá sai.

### 10.2 Agent profiles (`agents.rs`)

| Agent | Mode | Tools | Vai trò |
|---|---|---|---|
| `build` | primary | read · glob · grep · list · fetch · web_search · todo_write · write · edit · multi_edit · bash · **task** | mặc định — đọc, sửa, chạy lệnh (có duyệt) |
| `plan` | primary | read · glob · grep · list · fetch · web_search · todo_write · **task** | chỉ đọc — khảo sát và lập kế hoạch, không sửa file |
| `general` | subagent | read · glob · grep · list · fetch · web_search · write · edit · multi_edit · bash (gated chỉ khi user đã grant) | worker đa bước cho `task` |
| `explore` | subagent | read · glob · grep · list · fetch · web_search | tìm kiếm nhanh, read-only |

- UI (`TopBar`) có picker `build | plan` (lưu `localStorage["bytw.agent"]`), disable khi agent đang chạy.
- `send_message(..., agent?)` → `run_turn` nhận `agent` → `agents::primary()` (fallback `build`).
- **Allowlist được ép ở runtime:** `exec_tool` từ chối tool không nằm trong `ctx.allowed` —
  model "bịa" `write` trong mode `plan` cũng chỉ nhận lỗi tool, không ghi được file.
- System prompt = base + `role_prompt` của agent + hướng dẫn dùng `task` (chỉ khi agent có tool `task`).

### 10.3 Subagent & chạy song song

- **Tool `task`:** `{ description, prompt, subagent_type: "explore" | "general" }`.
- **`run_task`:** chạy vòng lặp riêng (tối đa 24 step) với:
  - `messages` mới tinh — chỉ có `prompt` của parent (không thấy lịch sử chat).
  - system prompt riêng của subagent + mô tả việc được giao.
  - danh sách tool theo allowlist của subagent (không có `task` → không lồng nhau).
  - **không hỏi quyền:** tool gated chỉ chạy nếu session đã có grant cho tool đó; nếu chưa →
    trả lỗi hướng dẫn subagent báo lại để parent xin duyệt (tránh 2 modal permission đè nhau).
  - Không ghi gì vào session messages của parent; chỉ trả báo cáo cuối cùng làm kết quả tool `task`.
- **Progress realtime:** `agent://task-progress { session, id (= tool_use id của task), delta }` —
  text subagent stream ra + dòng `· tool summary` mỗi lần gọi tool. UI cộng dồn vào
  `StreamTool.progress`, hiện trong ToolCard khi card đang mở.
- **Song song:** trong một assistant message, các tool **không gated** liền nhau (read/glob/grep/list/fetch/todo_write/task)
  được gom thành batch và chạy đồng thời bằng `futures_util::future::join_all` (kết quả giữ đúng
  thứ tự tool_use). Tool gated (`write/edit/multi_edit/bash`) vẫn chạy tuần tự sau permission gate.
  → Nhiều `task` trong một message = nhiều subagent chạy song song thật.
- **Huỷ turn:** `cancel` flag được check trong `stream_step` (có timeout 250ms) và vòng lặp subagent;
  các tool_use chưa chạy được đóng bằng ToolResult `[turn cancelled by user]` để history hợp lệ.
- **Giới hạn đã biết:** chưa có retry/backoff chung cho provider (thuộc backlog §9);
  retry riêng cho Anthropic 400 `max_tokens`/`thinking` đã có ở §10.5. Subagent dùng model riêng
  nếu khai báo `agent_models` (xem §10.5), mặc định dùng chung provider/model với parent.

### 10.4 Tools mở rộng & hỗ trợ model lớn

Thêm sau §10.1–10.3 (chi tiết tool ở §4.4, stream ở §4.3):

- **Tool mới:** `list` (liệt kê thư mục), `fetch` (GET URL → text), `multi_edit`
  (nhiều edit một call, all-or-nothing, gated), `todo_write` (task list lưu trong
  `session.todos`, emit `agent://todos`, hiện thành `.todo-bar` phía trên chat).
  `read` có thêm `offset`/`limit`; `grep` có thêm `path` để thu hẹp phạm vi.
- **Settings mới** (`Settings { max_tokens, context_limit }`, sửa trong ⚙ Settings → "Sinh output & ngữ cảnh"):
  - `max_tokens` (0 = auto): Anthropic mặc định 16384; OpenAI-compatible bỏ trống khi 0,
    tự chọn `max_completion_tokens` cho họ `o1*/o3*/o4*/gpt-5*`, `max_tokens` cho còn lại.
  - `context_limit` (mặc định 128000): `fit_history()` cắt lượt cũ nhất trước mỗi request;
    `compact_tool_results()` cắt bớt tool_result quá lớn (giữ đầu + cuối) nếu vẫn vượt.
- **Reasoning models:** stream `thinking_delta` (Anthropic) / `reasoning_content` /
  `reasoning` (DeepSeek, Qwen, Kimi, OpenRouter) → `agent://reasoning` → `<details class="reasoning">`
  trong bong bóng chat; không lưu vào message/history.
- **Anthropic prompt caching:** `cache_control: ephemeral` trên system, tool cuối, block cuối
  của message cuối → giảm chi phí/độ trễ cho agent loop nhiều bước.
- **Todo đồng bộ:** `write_todos()` trong `agent.rs` lưu session rồi `run_turn` reload session
  trước khi append tool_results để không ghi đè `todos` vừa cập nhật.
- **UI:** `ToolCard` có icon + summary cho tool mới (`list 📁`, `fetch 🌐`, `multi_edit 🧩`,
  `todo_write ✅`); `Chat` hiện `reasoning` + `.todo-bar`; `i18n` thêm key vi/en (cập nhật ở §10.5).

### 10.5 Đợt 3 — MCP, compaction, rules/commands, vision, web_search

- **Sửa lỗi provider/model (Anthropic):**
  - `model_max_out()` kẹp `max_tokens` theo họ model ngay từ request đầu (claude-opus-4-1 → 32000;
    claude-sonnet/opus/haiku-4 → 64000; claude-3-5/3-7 → 8192; claude-3/2/instant → 4096;
    model lạ → 8192). Nếu vẫn bị 400 có `max_tokens`/`output tokens`: parse giới hạn từ message
    (`parse_max_tokens_hint`) hoặc halve, tối đa 2 lần retry.
  - **Extended thinking:** `Settings.thinking_budget` (0 = tắt). `fit_thinking()` kẹp
    `1024 ≤ budget < max_tokens`; body thêm `"thinking": {"type":"enabled","budget_tokens":N}`.
    400 có `thinking` → tự tắt và retry một lần.
    `Block::Thinking { thinking, signature }` (mới) lưu reasoning + `signature_delta`; chỉ gửi lại
    trong `block_to_json` khi thinking đang bật và signature non-empty; message cuối không gắn
    `cache_control` lên block thinking. OpenAI-compatible bỏ qua `Block::Thinking` (reasoning
    provider-private).
  - **Ước lượng token:** `estimate_tokens()` tính ASCII ~4 ký tự/token, non-ASCII (tiếng Việt/CJK/
    emoji) ~1.5 ký tự/token; `Block::Image` tính 1600 token/ảnh.
  - **Trim note:** khi `fit_history()` bỏ bớt message, system prompt thêm dòng
    `[Note: N earlier message(s) were trimmed…]` để model không tưởng là còn nguyên ngữ cảnh.
  - `fetch` stream body với cap 1 MiB (`bytes_stream`) thay vì buffer cả file.
  - `TodoItem.priority` default `"medium"` (serde default + tool schema enum high/medium/low).
- **MCP client (`src-tauri/src/mcp.rs`):** stdio JSON-RPC 2.0 newline-delimited, protocol
  `2024-11-05`. `connect()` → `initialize` → `notifications/initialized`; `tool_defs()` gọi
  `tools/list` mỗi server, đặt tên `mcp__<server>__<tool>` (sanitize `[A-Za-z0-9_-]`, tối đa 64
  tool/server); `call_tool()` gọi lại `tools/list` để map tên thật rồi `tools/call` (timeout 180s),
  render `content` text/resource/image placeholder + `structuredContent`; kill child sau mỗi lần.
  Server lỗi khởi động bị bỏ qua khi lấy defs (không làm chết agent), chỉ lỗi khi gọi trực tiếp.
  Windows: lệnh không phải `.exe` chạy qua `cmd /C`; `creation_flags(CREATE_NO_WINDOW)`;
  `kill_on_drop(true)`. Settings: `mcp_servers: Vec<McpServerConfig { name, command, args, env, trusted }>`;
  `trusted=false` (mặc định) → bỏ qua khi lấy defs và từ chối trong `call_tool`.
- **Compaction bằng LLM (`src-tauri/src/compact.rs` + lệnh `compact_session`):**
  `/compact` (UI chặn và gọi command; `project::expand` trả `None`) → `pick_cut()` giữ ≥4 message
  cuối, lùi về đầu một user turn thuần (không phải tool_result) để cặp tool hợp lệ;
  `transcript()` rút gọn tool result (1500 ký tự) cap 80k ký tự; `summarize()` gọi `stream_chat`
  (không tool, max_tokens 4096, system prompt tóm tắt riêng); thay phần cũ bằng 1 message user
  `[Summary of earlier conversation — N messages were compacted…]` + assistant
  `"Understood — continuing from that summary."` + phần tail giữ nguyên; lưu & trả Session mới.
- **Rules & slash commands (`src-tauri/src/project.rs`):**
  - `rules_for()`: `AGENTS.md`, `.bytwcode/rules.md`, `rules` trong `.bytwcode/config.json`,
    ghép + cap 16k ký tự → `with_project_rules()` append vào system prompt main + subagent.
  - `.bytwcode/commands/<name>.md` (frontmatter `description:` hoặc heading đầu), `$ARGUMENTS`.
  - `list_commands` (Tauri command) trả builtin `compact`/`check` + project commands cho `/` menu.
  - `expand()` trong `send_message`: `/check` → prompt chạy `check_command` (hoặc hướng dẫn cấu
    hình); `/tên args` → template đã thay `$ARGUMENTS`; không khớp → gửi nguyên văn.
  - **Auto-check:** `check_command` trong config; sau khi có `write`/`edit`/`multi_edit` thành công,
    `run_turn` chạy `bash` với lệnh đó (timeout 180s) và append `[auto-check] …` vào tool result
    cuối để model thấy lỗi ngay trong cùng turn. Lệnh bị blocklist chặn → bỏ qua kèm ghi chú;
    project chưa có trong `trusted_projects` → hỏi quyền một lần (`scoped: project::<path>`,
    nút "Trust this project's check command" lưu vào Settings).
- **Per-agent model:** `Settings.agent_models: HashMap<String, String>` dạng `"provider||model"`;
  `run_task()` tra theo `sub.name`, tìm provider cfg theo tên (rỗng = giữ provider parent), fallback
  model parent. UI: Settings → "Model cho subagent" cho từng subagent.

### 10.6 Đợt 4 — Diff preview, checkpoint, git, auto-debug, fallback, usage

- **Diff preview (`tools/fs.rs::preview_diff`):** trước khi hỏi quyền cho `write/edit/multi_edit`,
  `request_permission` tính diff trước/sau theo dòng (trim prefix/suffix chung, 2 dòng context,
  cap 400 dòng/12k ký tự) và gửi trong `permission-request {diff}`; modal hiển thị khối
  `.perm-diff` trước khi duyệt. `edit` mô phỏng thay đổi thật (old_string → new) nên diff đúng;
  old_string không tìm thấy → hiện cảnh báo trong diff.
- **Checkpoint (`src-tauri/src/checkpoint.rs`):** trước khi chạy tool biến đổi file đã được duyệt,
  snapshot bytes cũ của mọi path (`tools::fs::touched_paths`) vào
  `appData/checkpoints/<session>/files/<id>__<i>.bin` + `index.json` (giữ tối đa 50, xoá blob cũ
  theo FIFO). Commands: `list_checkpoints(session_id)` (mới nhất trước) và
  `restore_checkpoint(session_id, id)` — ghi lại bytes cũ (hoặc xoá file chưa tồn tại trước đó),
  truncate index về trước checkpoint đã chọn. UI: nút ⏪ trên top bar + nút ⟲ từng dòng.
- **Git (`src-tauri/src/git.rs` + commands `git_*`):** bọc `git` cục bộ (CREATE_NO_WINDOW trên
  Windows): `status --short --branch`, `diff [--cached]` (cap 40k), `log --oneline -n`, `commit -m`
  (tuỳ chọn `add -A`), `branch --show-current`, `switch -c <name>`, `rev-parse` cho `is_repo`.
  Panel ⑂ trên top bar: tab status/diff, ô commit + stage-all, tạo nhánh.
- **Auto-debug loop:** sau khi sửa file, `run_turn` chạy `check_command` (nếu trusted & không
  blocklist) → gắn kết quả + `round N/max` vào tool result; check lỗi (`[exit code:]`) tăng
  `check_rounds`, đạt `Settings.check_max_rounds` (mặc định 3) thì dừng auto-check trong turn và
  báo model tóm tắt lỗi; check pass reset bộ đếm.
- **Model fallback:** `Settings.fallback_models: Vec<String>` (`"provider||model"`). Khi
  `stream_step` lỗi trước khi có text/thinking/tool_call (không phải cancel), thử lần lượt; thành
  công thì đổi `cfg/model` cho phần còn lại của turn và emit `agent://status {fallback}`.
- **Token/cost (`SessionUsage` + event `agent://usage`):** mỗi bước cộng
  `estimate_tokens(system + messages)` vào `prompt_tokens`, text/thinking/tool-call JSON vào
  `completion_tokens`; `models::estimate_cost_usd` tra bảng giá xấp xỉ theo prefix model
  (USD/1M in-out). Lưu vào `Session.usage` (serde default nên session cũ vẫn load) + emit cho
  chip trên top bar.
- **Review mode (`agents.rs`):** primary agent thứ ba — chỉ read/glob/grep/list/fetch/web_search/
  todo_write/task; role prompt yêu cầu báo cáo theo severity + đề xuất unified diff, không sửa file.
- **Skills (`project.rs::skills_summary`):** `.bytwcode/skills/<tên>/SKILL.md` hoặc `<tên>.md` —
  tên + dòng mô tả đầu + path tương đối được append vào project rules trong system prompt để agent
  biết và `read` nguyên SKILL.md khi task khớp.

### 10.7 Đợt 5 — Reliability layer, capability registry, resume, palette

- **Loop protection:** `run_turn` đếm số model step mỗi turn (`Settings.max_steps`, mặc định 50) —
  vượt cap thì emit error + dừng sạch. Loop guard: key `tool_name + JSON input` — gọi y hệt quá
  `Settings.max_tool_repeats` (mặc định 3) lần trong một turn bị từ chối với tool result
  `[loop guard]`, áp cho cả tool gated lẫn batch chạy song song.
- **Provider capability registry:** `ProviderCapabilities { tools, vision, reasoning }` trên từng
  provider (checkbox trong Settings). `stream_chat` gate theo capability: không vision → strip
  `Block::Image`; không tools → gửi request không tool defs; Anthropic thinking chỉ bật khi
  `reasoning` — thay vì đoán theo tên model.
- **Endpoint compatibility test:** command `test_provider(name)` — request chat 1 token tới
  `{base}/chat/completions` hoặc `/v1/messages` (model đầu tiên trong danh sách), trả
  `OK · {ms}ms · {model}` hoặc lỗi HTTP + body. Nút "Test" trên từng provider card.
- **Task Resume:** session kết thúc giữa chừng (tool_use không có tool_result) → banner
  "Resume turn" trong Chat → command `resume_turn`: đóng các tool_use lơ lửng bằng tool_result
  `[turn was interrupted]` rồi spawn `run_turn` tiếp tục từ lịch sử đã lưu.
- **Project memory:** `.bytwcode/memory.md` được load như project rules; system prompt hướng dẫn
  agent append kiến thức bền vững (build command, convention, pitfall) vào file này thay vì nói lại
  trong chat — kiến thức sống qua nhiều session.
- **Command Palette (Ctrl+K):** overlay tìm session, slash command và action (new chat, settings,
  theme, ngôn ngữ, /compact) với điều hướng bàn phím — `Palette.tsx` mount trong `App.tsx`.
- **File Change Panel:** panel ⏪ liệt kê thêm tổng hợp file agent đã sửa trong session (union các
  checkpoint path).

### 10.8 Đợt 6 — Model orchestration, turn budget, verification pipeline

- **Capability registry (`src-tauri/src/capabilities.rs`):** bảng builtin theo prefix model
  (`claude-*`, `gpt-5`, `o3/o4/o1`, `deepseek-*`, `gemini-2/3`, `qwen3`, `glm-4`, `kimi-k2`,
  `grok-4`, `llama-4`, `mistral-large`) với tools/parallel_tools/vision/reasoning/context_window/
  max_output; override thủ công per-model trong `<appData>/model_caps.json` (override thắng builtin).
  `run_turn` AND capabilities model với checkbox provider (checkbox = hard gate), và
  `context_limit = min(settings, caps.context_window)` khi model khai báo.
- **Turn budget:** `Settings.max_turn_tokens` / `max_turn_cost_usd` (0 = tắt) — cộng dồn usage ước
  lượng sau mỗi step; vượt thì dừng turn sạch kèm báo cáo token/tiền đã tiêu.
- **Verification pipeline (`project.rs::verification_steps`):** `.bytwcode/config.json` hỗ trợ
  `verification_profile` (quick/standard/full/custom) + `verification_commands`; tự phát hiện
  lệnh theo marker dự án (Cargo.toml → cargo fmt/clippy/test; package.json scripts → lint/typecheck/
  test; pyproject → ruff/pytest; go.mod → go vet/test). Auto-check chạy pipeline theo thứ tự,
  **dừng ở step fail đầu** để model sửa rồi verify lại; fallback về `check_command` cũ.
- **Tool side-effect class (`tools::side_effect_class`):** none / reversible (write/edit/multi_edit —
  undo được bằng checkpoint) / external (bash, task, mcp__*). Journal + resume dùng class để cảnh
  báo đúng mức: external → outcome UNKNOWN, không được re-run mù; reversible → verify rồi restore
  checkpoint nếu cần.
- **Artifact output:** tool output > 40k ký tự → ghi nguyên bản vào
  `appData/artifacts/<session>/<tool_use_id>.txt`, model chỉ nhận head 8k + tail 2k + đường dẫn —
  log build dài không nuốt context.
- **Subagent roles mới:** `tester` (chạy test khi bash đã grant, báo chẩn đoán file:line), `reviewer`
  (review diff/tệp, chỉ đọc), `security` (audit injection/traversal/secrets, chỉ đọc) — hiện trong
  Settings để gắn model riêng như subagent khác.

### 10.9 Đợt 7 — Router Auto/Smart, code index, file ownership, memory schema

- **Model Router (`src-tauri/src/router.rs`):** `Settings.router_mode` = manual | auto | smart;
  auto: `classify()` theo keyword EN+VI → Fast (explain/summarize/tìm file) / Reasoning
  (architecture/refactor/security/plan) / Code (mặc định); chọn model từ
  `router_fast/router_reasoning/router_code` (`provider||model`, resolve: provider phải tồn tại,
  model phải nằm trong danh sách nếu có). Chỉ swap **một lần đầu turn** trong `run_turn` — không
  bao giờ giữa turn (chống chi phí spike); emit `agent://status {router, model}`. Smart: append
  `SMART_ADDENDUM` vào system prompt yêu cầu tự review bằng subagent sau khi sửa. Entry thiếu/sai →
  fallback model người dùng chọn.
- **Code index (`src-tauri/src/index.rs`, tree-sitter 0.25 + grammars 0.23):** parse Rust/TS/TSX/
  JS/PY (ts/tsx/js/py) thành symbol {name, kind, file, line, signature}; Rust impl định danh
  `Type::method` (DFS tường minh, không đệ quy). Index JSON tại `<appData>/index/<fnv64(cwd)>.json`,
  incremental theo mtime (max 6000 file, 512KB/file, skip target/node_modules/.git/…).
  Tools `find_symbol` (exact → prefix → contains, cap 40) và `code_refs` (regex word-boundary,
  loại dòng định nghĩa, cap 60) chạy trong `spawn_blocking`; smoke tests
  (`cargo test --lib`) xác minh parser + grammar ABI.
- **File ownership (cross-session):** `AppState.file_locks: HashMap<path, session>` — trước khi
  chạy write/edit/multi_edit (cả main turn lẫn subagent `run_task`), claim mọi path; path do
  session khác đang giữ → từ chối với thông báo xung đột; unlock sau khi tool xong. Cùng
  `busy_sessions` (một turn/session) → hai agent song song không thể ghi đè cùng file.
- **Memory schema (`project.rs::MEMORY_SCHEMA`):** khi `.bytwcode/memory.md` tồn tại, system prompt
  nhận block quy định bullet `- [tag] date — content (source)`, 5 tag, cấm secrets, sửa thay vì
  chồng mâu thuẫn — provenance thay vì dump tự do.
- **Sửa lỗi compile theo CI:** grammars 0.23 không có `language()` → dùng `LANGUAGE` const;
  `Lang` thêm `PartialEq`; capture `is_find` thay vì borrow `tname` qua `spawn_blocking`.
- **Vision (`Block::Image { media_type, data }`, `ImageAttachment`):** composer kéo-thả / paste /
  nút 📎 (tối đa 8 ảnh, 8 MB/ảnh, preview + xoá); `send_message(..., attachments?)` chuẩn hoá base64
  (bỏ prefix `data:`), lưu cùng message user; Anthropic `block_to_json` → `type:image` source base64;
  OpenAI → content array `{type:"image_url", image_url:{url:"data:…"}}`; `MessageView` render ảnh;
  `compact::transcript` ghi `[image attached]`.
- **`web_search`:** `tools::web_search_def()` chỉ thêm vào defs khi `Settings.search_api_key` non-empty
  và agent có `"web_search"` trong allowlist (đã thêm cho build/plan/general/explore); `exec_tool`
  gọi `tools::net::web_search` (Brave Search API `/res/v1/web/search`, header
  `X-Subscription-Token`). Không có key → tool không xuất hiện và bị từ chối nếu bịa tên.
- **UI mới:** `store.ts` thêm `commands`, `compacting`, `refreshCommands()`, `compact()`, `send(text,
  attachments?)`; `Chat.tsx` menu `/` (điều hướng phím), gợi ý `@file` (`suggest_files`), preview ảnh;
  `SettingsModal.tsx` thêm `thinking_budget`, `search_api_key`, `mcp_servers`, `agent_models`;
  `MessageView.tsx` render `thinking` (details) + ảnh user; CSS `.composer-menu`, `.attachments`,
  `.user-images`, `.msg-img`.
