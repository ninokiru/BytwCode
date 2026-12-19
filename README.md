# BytwCode

> AI coding agent cho desktop — lấy cảm hứng từ [opencode](https://github.com/anomalyco/opencode),
> viết bằng **Rust + TypeScript (Tauri 2)**.

![status](https://img.shields.io/badge/status-M0--M2_in_progress-blue)

## Kiến trúc

```
UI (React/TS)  ⇄  Tauri IPC (commands + events)  ⇄  Core (Rust)
                                                   ├─ Agent loop (nhiều bước, cancellable)
                                                   ├─ Agent profiles: build · plan (+ subagent general · explore)
                                                   ├─ Providers: Anthropic + OpenAI-compatible
                                                   │   (OpenAI · OpenRouter · Groq · DeepSeek ·
                                                   │    Gemini · Ollama · custom API của bạn)
                                                   ├─ Tools: read · glob · grep · list · fetch · web_search · todo_write · write · edit · multi_edit · bash · task
                                                   ├─ MCP client (stdio JSON-RPC → tool mcp__<server>__<tool>)
                                                   ├─ Project rules (AGENTS.md, .bytwcode/) + slash commands
                                                   ├─ Permission gate (once / always / deny)
                                                   ├─ Auto-update (Tauri updater, ký minisign)
                                                   └─ Storage: appData JSON (v2: SQLite)
```

Chi tiết: [docs/DESIGN.md](docs/DESIGN.md) · Lộ trình: [docs/PLAN.md](docs/PLAN.md) ·
Nghiên cứu & nguồn tham khảo: [docs/RESEARCH.md](docs/RESEARCH.md)

## Dev (máy không cần Rust)

```bash
npm install
npm run dev        # chỉ UI (React) trên browser — IPC sẽ báo lỗi, bình thường
```

Code Rust được **kiểm tra & build hoàn toàn trên GitHub Actions**:

- **CI** — mỗi push: `tsc + vite build` (frontend) + `cargo clippy` (Rust, Windows runner)
- **Release** — push tag `v*` (hoặc chạy tay workflow): build NSIS/MSI, đính kèm GitHub Release (draft)

```bash
git tag v0.1.0 && git push origin v0.1.0   # → Actions build .exe → tải ở Releases
```

## Cấu hình provider (trong app: ⚙ Settings)

| Kind | Dùng cho | base_url ví dụ |
|---|---|---|
| `anthropic` | Claude | `https://api.anthropic.com` |
| `openai` | OpenAI-compatible (gần như mọi nhà) | `https://api.openai.com/v1` · `https://openrouter.ai/api/v1` · `http://localhost:11434/v1` (Ollama) |

Custom API của bạn = kind `openai` + base_url của bạn. Xong.

## Agent modes & subagent

Chọn ở picker cạnh model trên TopBar:

| Agent | Quyền | Dùng khi |
|---|---|---|
| `build` | read · glob · grep · list · fetch · web_search · todo_write · write · edit · multi_edit · bash · task | mặc định — sửa code, chạy lệnh (có duyệt) |
| `plan` | read · glob · grep · list · fetch · web_search · todo_write · task | khảo sát & lập kế hoạch, **không sửa file** |

Agent chính có thể gọi tool `task` để giao việc cho **subagent** có context riêng:

- `explore` — chỉ đọc (read/glob/grep/list/fetch/web_search), tìm kiếm nhanh.
- `general` — đa bước; chỉ dùng được write/edit/multi_edit/bash nếu session đã được bạn duyệt (Always) tool đó.

Mỗi subagent có thể dùng model riêng (⚙ Settings → **Model cho subagent** — lưu dạng `provider||model`,
mặc định dùng chung model chat).

Nhiều `task` trong cùng một message chạy **song song**; text + hoạt động của subagent hiện live
trong card `task`. Subagent không thấy lịch sử chat → prompt giao việc cần tự chứa đủ ngữ cảnh.

## Tools

| Tool | Ghi chú |
|---|---|
| `read` | đọc file có số dòng; `offset`/`limit` để đọc file lớn theo trang |
| `glob` · `grep` | tìm file theo pattern / regex (`grep` nhận thêm `include`, `path`) |
| `list` | liệt kê thư mục (không đệ quy) |
| `fetch` | GET http(s) URL → text (HTML được tách thành plain text); body cap 1 MiB khi stream |
| `web_search` | tìm web qua Brave Search API — chỉ xuất hiện khi đã nhập API key trong Settings |
| `todo_write` | danh sách việc nhiều bước, lưu trong session + hiện thanh todo trên chat |
| `write` · `edit` · `multi_edit` | ghi file / thay chuỗi exactly-once / nhiều edit all-or-nothing (cần duyệt) |
| `bash` | chạy lệnh trong cwd của session (cần duyệt) |
| `task` | giao việc cho subagent |
| `mcp__<server>__<tool>` | tool từ MCP server (stdio) cấu hình trong Settings |

## Model lớn & ngữ cảnh

Trong ⚙ Settings → **Sinh output & ngữ cảnh**:

- **Max output tokens** (0 = auto): Anthropic mặc định 16384 nhưng tự kẹp theo giới hạn từng model
  (claude-3-5/3-7: 8192, claude-3/2: 4096, claude-opus-4-1: 32000, dòng 4 còn lại: 64000);
  gặp 400 về `max_tokens` thì tự hạ theo gợi ý trong lỗi rồi retry. OpenAI-compatible bỏ trống khi 0
  (tự dùng `max_completion_tokens` cho họ `o1/o3/o4/gpt-5`).
- **Context window** (mặc định 128000): lịch sử cũ tự được cắt để request vừa ngân sách
  (giữ nguyên cặp tool_use/tool_result hợp lệ); tool result quá lớn bị rút gọn đầu+cuối.
  Khi cắt bớt, model được thông báo qua system prompt; ước lượng token tính trọng số riêng cho
  ký tự non-ASCII (tiếng Việt/CJK/emoji ~1.5 ký tự/token).
- **Thinking budget** (Anthropic, 0 = tắt): bật extended thinking; budget tự kẹp theo output cap
  (`min(budget, max_tokens - 1024)`, tối thiểu 1024); block `thinking` + `signature` được lưu và
  gửi lại nguyên vẹn qua các lượt tool-use; model không hỗ trợ thinking → tự tắt và retry.
- **`/compact`**: gõ `/compact` trong composer (hoặc chọn trong menu `/`) → gọi model tóm tắt các
  lượt cũ, thay bằng 1 message summary, giữ nguyên 4 message gần nhất.
- Model reasoning (DeepSeek `reasoning_content`, Anthropic `thinking_delta`) hiện trong mục
  **Suy luận** có thể thu gọn; Anthropic được bật prompt caching tự động.

## Rules, slash commands & auto-check

- **Rules:** `AGENTS.md` ở root project, `.bytwcode/rules.md`, và field `rules` trong
  `.bytwcode/config.json` — tự append vào system prompt (cả agent chính lẫn subagent), cap 16k ký tự.
- **Slash commands:** `.bytwcode/commands/<tên>.md` (frontmatter `description:` tùy chọn), gọi bằng
  `/<tên> [args]`; `$ARGUMENTS` trong file được thay bằng phần args. Có sẵn built-in `/compact`, `/check`.
- **Auto-check:** khai báo `check_command` trong `.bytwcode/config.json`; sau mỗi lần `write`/`edit`/
  `multi_edit` thành công, app chạy lệnh đó và append output vào tool result cuối để model tự sửa lỗi.

```json
// .bytwcode/config.json
{ "check_command": "npm run build", "rules": "Trả lời bằng tiếng Việt." }
```

## MCP servers

⚙ Settings → **MCP servers**: thêm `name`, `command`, `args` (phân tách bằng dấu phẩy), `env`
(`KEY=VALUE`, phân tách bằng dấu phẩy). Client là stdio JSON-RPC tối giản (`src-tauri/src/mcp.rs`,
protocol `2024-11-05`), khởi chạy server theo từng lần gọi rồi tắt — không để process mồ côi.
Tool hiện với model dưới tên `mcp__<server>__<tool>`. Trên Windows, lệnh không kết thúc bằng `.exe`
(như `npx`, `uvx`) được chạy qua `cmd /C`.

## Ảnh đính kèm (vision)

Kéo-thả ảnh vào composer, dán từ clipboard, hoặc nút 📎 (PNG/JPEG/WebP/GIF, tối đa 8 ảnh, 8 MB/ảnh).
Ảnh lưu dạng base64 trong message (`Block::Image`) và gửi cho model: Anthropic dùng block `image`
base64; OpenAI-compatible dùng `image_url` data URL. `/compact` và ước lượng token tính ảnh theo
số ảnh (1.600 token/ảnh), không theo kích thước base64.

## Auto-update

App tự kiểm tra bản mới khi khởi động (và có nút **Kiểm tra cập nhật** trong ⚙ Settings).
Bản phát hành phải được ký bằng khoá updater:

- Public key: `plugins.updater.pubkey` trong `src-tauri/tauri.conf.json`.
- Private key: giữ local (`%USERPROFILE%\.tauri\bytwcode.key`) + thêm GitHub secret
  `TAURI_SIGNING_PRIVATE_KEY` (nội dung file key). **Không commit private key.**
- Phát hành: bump `version` trong `src-tauri/tauri.conf.json`, tag `v<version>`, push →
  workflow build + ký + tạo `latest.json` → **Publish** release (draft thì app chưa thấy).
