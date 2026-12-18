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
├── agent.rs              AGENT LOOP — trái tim của app
├── providers/
│   ├── mod.rs            enum ProviderKind + dispatch, StreamEvent chung
│   ├── anthropic.rs      Messages API + SSE (tool_use, input_json_delta…)
│   └── openai.rs         OpenAI-compatible + SSE (dùng cho custom API)
├── tools/
│   ├── mod.rs            Đăng ký tool, JSON schema, execute(), permission tier
│   ├── fs.rs             read · write · edit · glob · grep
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
         6. Với mỗi tool_use:
              a. Tier = gated? → phát PermissionRequest, CHỜ UI trả lời
              b. Từ chối → ToolResult lỗi "User denied"
              c. Chấp nhận → execute() → ToolResult (cap dung lượng output)
         7. Append tool_results vào lịch sử → quay lại bước 1
```

- **Huỷ turn:** mỗi turn có cờ cancel; check ở đầu vòng lặp và giữa lúc stream.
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
thành `StreamEvent { TextDelta | ToolUseStart | ToolUseDelta | ToolUseEnd | Done | Error }`.

### 4.4 Tools (v1) — 6 tool cốt lõi

| Tool | Tier | Mô tả |
|---|---|---|
| `read` | safe | Đọc file, đánh số dòng, cap 2000 dòng / 256KB |
| `glob` | safe | Tìm file theo pattern (`**/*.rs`), cap 200 kết quả, skip `.git`/`node_modules` |
| `grep` | safe | Regex trong tree, trả `file:line:text`, cap 200 match |
| `write` | **gated** | Ghi/tạo file |
| `edit` | **gated** | Thay chuỗi exactly-once (old_string phải duy nhất) |
| `bash` | **gated** | Chạy lệnh, timeout 120s, cap output, ẩn window trên Windows |

Schema khai báo bằng JSON Schema (đúng chuẩn cả 2 loại API yêu cầu).

### 4.5 Permissions

- UI nhận `permission-request {id, tool, input}` → modal 3 nút:
  **Approve once · Always (session này) · Deny**
- `respond_permission(id, decision)` → resolve channel mà agent đang chờ.
- Ghi nhớ "Always" theo `(session, tool_name)`.

### 4.6 Lưu trữ

```
appData/bytwcode/
├── settings.json      providers (api_key), default model
└── sessions/
    └── <id>.json      { id, title, cwd, created_at, messages[], grants[] }
```

Ghi atomic (tmp + rename). v2 migrate sang SQLite khi cần tìm kiếm/đa device.

## 5. Bridge — IPC contract

**Commands (UI → Core):** `create_session(cwd)` · `list_sessions` · `get_session(id)`
· `send_message(session_id, text)` · `cancel_turn(session_id)`
· `respond_permission(id, decision)` · `get_settings` · `save_settings(s)`
· `pick_folder` (dialog plugin)

**Events (Core → UI), prefix `agent://`:**
`token {session, delta}` · `tool-start/{tool-end} {session, …}`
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
| `ci.yml` | push / PR | `tsc + vite build` (frontend) · `cargo check` + `clippy -D warnings` (Rust, có cache) |
| `release.yml` | tag `v*` hoặc tay | `tauri-action` build → **NSIS `.exe` + MSI** → đính kèm GitHub Release |

- Windows-first (máy user là Windows). Matrix macOS/Linux thêm ở M4.
- Code signing: để sau (chưa có cert) — SmartScreen sẽ cảnh báo, chấp nhận ở giai đoạn đầu.

## 8. Bảo mật & giới hạn

- API key lưu `settings.json` trong appData (v1). v2: `keyring` crate → OS keychain.
- `bash` chạy trong cwd của session, không sandbox ở v1 (desktop app local, user là owner máy).
  v2 cân nhắc: chặn danh sách lệnh phá hoại, xác nhận thêm cho `rm -rf`/format…
- Cap mọi output của tool (tránh nuốt context), cap tokens lịch sử (cắt tool result cũ nhất trước).

## 9. Sau MVP (backlog có chủ đích)

Diff viewer cho edit · MCP client · subagents (`@general`) · plugin system ·
auto-update (tauri updater) · sync multi-device · SQLite · multi-platform builds · ký số.
