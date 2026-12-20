# BytwCode

<p align="center">
  <img src="src/assets/bytw-mark.png" width="72" alt="Bytw">
</p>

**BytwCode** — desktop AI coding agent (kiểu opencode / Claude Code) chạy trên
Windows, viết bằng **Rust + TypeScript (Tauri 2)**. Agent đọc hiểu codebase, sửa
file, chạy lệnh, tự kiểm tra — và **hỏi bạn trước** khi làm gì đó nhạy cảm.

> Lấy cảm hứng kiến trúc từ [opencode](https://github.com/anomalyco/opencode),
> [DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) và Claude Code.

---

## ✨ Tính năng

### Agent
- **Agent loop nhiều bước** — gọi tool liên tiếp cho tới khi xong việc; nút Stop
  huỷ an toàn giữa chừng, lưu lại phần đã làm
- **3 agent mode**: `Build` (đọc + sửa + chạy) · `Plan` (chỉ đọc) · `Review`, và
  **subagents** chạy song song với context riêng (`task` tool)
- **Hỏi người dùng giữa run** — tool `ask_user` tạm dừng để bạn trả lời câu
  hỏi/trắc nghiệm rồi tiếp tục
- **Repeat guard** — phát hiện vòng lặp tool bế tắc và nhắc model đổi cách
- **Todo list** — agent tự lập kế hoạch và theo dõi tiến độ hiển thị trên UI

### Tools (20+)
`read` · `write` · `edit` · `multi_edit` · `bash` (timeout + ẩn window) ·
`bash_bg` + `job_output/wait/cancel/list` (**lệnh chạy nền**) · `glob` · `grep` ·
`list` · `fetch` · `web_search` · `todo_write` · `ask_user` · `task` ·
`find_symbol` (tree-sitter) · `code_refs` · `git_*`

### Context engine
- **Auto-compaction** — tự tóm tắt lịch sử khi gần đầy context window
- **Tree-sitter symbol index** — tìm định nghĩa nhanh hơn grep
- **Model router** — auto/smart chọn model theo loại việc
- **Journal + resume** — tắt app giữa chừng, mở lại tiếp tục đúng chỗ
  (không chạy lại lệnh gây side effect)

### Models — "mang model của bạn"
12+ provider first-class, mỗi loại điền sẵn base URL + model gợi ý:

| | | | |
|---|---|---|---|
| Claude | OpenAI | **DeepSeek** | **Qwen (DashScope)** |
| **GLM (Zhipu)** | **Gemini** | **Kimi (Moonshot)** | OpenRouter |
| Groq | Together | MiniMax | NVIDIA · xAI · Mistral |
| **Ollama (local)** | **LM Studio (local)** | *custom API* | |

- **API key write-only**: key lưu vào **Windows Credential Manager** (keyring),
  UI không bao giờ nhận lại key gốc — chỉ thấy "đã lưu", thay/xoá khi cần
- **Fetch models** — hỏi endpoint có những model nào, tick chọn để thêm
- **Think levels** — Auto · Off · Low · Medium · High · Max · **Ultra (64k)**

### Đáng tin cậy
- **Permission gate**: Approve once / Always (session) / Always (global) / Deny —
  thu hồi bất cứ lúc nào; command blocklist + allowlist
- **Checkpoints** — snapshot file trước khi agent ghi; restore 1 click
- **File claims** — 2 session chạy song song không ghi đè file của nhau
- **Usage statistics** — token in/out, số request, theo model/ngày, cost ước
  tính (dùng số usage thật từ provider API khi có)

### UI
- ChatGPT/Claude-style: chat căn giữa, bong bóng tin nhắn, composer nổi
- **Light/Dark** theme · **Tiếng Việt + English** · phím tắt đầy đủ
- **Command palette** (Ctrl+K) · **@-file mentions** · **slash commands** ·
  đính kèm ảnh (vision) + **file bất kỳ** (agent tự đọc)
- **Diff view** trước/sau khi agent sửa file
- **Git panel** ngay trong app: status · diff · commit · branch
- **Deliverables** — tổng hợp file đã đổi sau mỗi turn

## 🏗 Kiến trúc

```
┌─────────── UI (React/TS, webview) ───────────┐
│  Sidebar  TopBar  Chat  Composer  Modals     │
└──────────────┬───────────────────────────────┘
               │ Tauri IPC (29 commands + 11 events)
┌──────────────┴───────────────────────────────┐
│                CORE (Rust)                   │
│  Agent loop ── Providers (SSE streaming)     │
│       │            Anthropic + OpenAI-compat │
│  Tools (20+)   Permission gate   Router      │
│  Sessions  Checkpoints  Journal  MCP client  │
│  Secrets (OS keyring)  Model router  Index   │
└──────────────────────────────────────────────┘
```

Chi tiết: [docs/DESIGN.md](docs/DESIGN.md) · Quy ước cho AI agent:
[AGENTS.md](AGENTS.md) · Lịch sử thay đổi: [CHANGELOG.md](CHANGELOG.md)

## 📥 Cài đặt

Tải bản mới nhất ở tab [**Releases**](https://github.com/ninokiru/BytwCode/releases)
→ `BytwCode_<ver>_x64-setup.exe`.

> Bản beta chưa ký số — Windows SmartScreen sẽ cảnh báo: *More info → Run anyway*.

## 🚀 Bắt đầu

1. **⚙ Settings → Providers** → bấm chip nhà cung cấp (vd `+ DeepSeek`) → dán
   API key → Save. Key lưu vào Credential Manager, không bao giờ hiện lại
2. **+ New chat** → chọn thư mục dự án (có thể đổi sau trong top bar)
3. Nhắn: *"Đọc codebase này và tóm tắt"* — agent tự đọc, tự trả lời
4. Cho nó sửa code → duyệt **permission** → xem **diff** → chạy test

Đặt file **`AGENTS.md`** ở gốc dự án để định luật riêng cho agent (ngôn ngữ,
convention, lệnh build…) — tự động nạp vào prompt mỗi phiên.

### Chạy từ source (UI only)

```bash
npm install
npm run dev    # → http://localhost:1420 (invoke lỗi trong browser là bình thường)
```

### Dùng làm MCP server

BytwCode có thể **phơi tools của mình cho AI agent khác** qua MCP stdio:

```bash
bytwcode.exe mcp-serve
```

Cấu hình ở Claude Code / opencode / bất kỳ MCP client nào — agent của họ gọi
read/write/edit/bash… do BytwCode thực thi.

## 🛠 Phát triển

- **Frontend**: Node 22 + `npm run build` (tsc strict) — không cần Rust trên máy
- **Rust**: build & kiểm tra hoàn toàn trên GitHub Actions (Windows + Linux clippy)
- **Release**: tự động theo version scheme `v<semver>-B<DDMMYY>-<N>-beta`
  — semver chỉ nâng khi owner yêu cầu, mã ngày + số build tự sinh

## 🙏 Credits

Kiến trúc và UX tham khảo từ các dự án mở tuyệt vời:
[opencode](https://github.com/anomalyco/opencode) ·
[DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) ·
[Claude Code](https://claude.com/claude-code) · [Aider](https://aider.chat) ·
[Cline](https://cline.bot)
