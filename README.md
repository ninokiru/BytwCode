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
- **Release** — tự động khi `version` trong `src-tauri/tauri.conf.json` chưa có release;
  tag dạng `v<semver>-B<DDMMYY>-beta` (mã ngày tự sinh, vd `B191226` = 19/12/2026).
  Semver chỉ nâng khi owner yêu cầu; cùng ngày chỉ build 1 lần.

Tải bản mới nhất ở tab **Releases** (`BytwCode_<ver>_x64-setup.exe`).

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
(như `npx`, `uvx`) được chạy qua `cmd /C`. Mỗi server phải được tick **Trust this server** trong
Settings thì tool của nó mới được expose/gọi — server stdio chạy code tuỳ ý trên máy, chỉ tin cậy
server bạn tự cài và đã xem qua.

## Bảo mật

- **API key** lưu trong OS keyring (Windows Credential Manager qua `keyring` crate); key plaintext
  cũ trong `settings.json` được tự migrate sang keyring rồi xoá khỏi file.
- **Quyền theo phạm vi:** modal permission có nút "Always allow this command/path" (grant đúng lệnh
  `bash` hoặc đúng đường dẫn `write/edit`) bên cạnh grant rộng cả tool; nút 🛡 trên top bar liệt kê
  grant của session và cho thu hồi từng cái hoặc toàn bộ.
- **Lệnh phá hoại** (`rm -rf`, `del /f`, `format`, `shutdown`, `git push --force`…) luôn hỏi lại dù
  đã grant `bash`; subagent không chạy được lệnh phá hoại. **Bash blocklist** trong Settings chặn
  hẳn theo chuỗi con.
- **Giới hạn workspace:** `read/write/edit/glob/grep/list` chỉ thao tác trong thư mục session
  (chặn `..`/đường dẫn tuyệt đối/symlink escape) trừ khi bật "Allow tools outside the workspace".
- **Auto-check:** `check_command` của dự án chỉ tự chạy khi dự án đã được trust (hỏi một lần, lưu vào
  Settings → trusted projects). Sau khi sửa file, agent chạy check → đọc lỗi → tự sửa → chạy lại,
  giới hạn `check_max_rounds` vòng lỗi mỗi turn (mặc định 3, đặt trong Settings).

## Checkpoint · Git · Token

- **Checkpoint / Undo:** trước mỗi `write/edit/multi_edit` được duyệt, nội dung cũ của mọi file bị
  động đến được snapshot vào `<appData>/checkpoints/<session>/` (budget 20 MB/lần sửa) — **snapshot
  lỗi thì mutation bị từ chối**, không có sửa không backup. Nút ⏪ trên top bar liệt kê checkpoint
  (tối đa 50) và khôi phục về thời điểm bất kỳ: ghi atomic (tmp+rename) từng file, lỗi giữa chừng thì
  rollback về trạng thái trước khi restore; restore bị chặn khi agent đang chạy trong session.
- **Execution journal:** mỗi tool call được ghi `started` trước khi chạy và `completed` kèm kết quả
  sau khi chạy (`appData/journal/`) — resume một turn bị ngắt giữa tool call sẽ đánh dấu outcome
  UNKNOWN (có thể đã thực thi: commit, publish, xoá…) và bắt model kiểm chứng trước khi lặp lại,
  thay vì chạy mù side-effect.
- **Bash allowlist (restricted mode):** để trống = shell đầy đủ với quyền OS; nhập danh sách
  executable (npm, git, cargo…) trong Settings → chỉ lệnh bắt đầu bằng các executable đó được chạy.
- **Diff preview:** hộp thoại permission hiển thị diff trước khi áp dụng cho `write/edit/multi_edit`
  (trước/sau theo dòng, cap 12k ký tự) — duyệt là duyệt đúng thay đổi đã xem.
- **Git panel:** nút ⑂ trên top bar xem `status`/`diff`, commit (tuỳ chọn stage tất cả) và tạo nhánh
  mới — gọi `git` cục bộ trong thư mục session.
- **Token & cost:** mỗi bước gọi model được ước lượng token (in/out, tính theo text) + chi phí USD
  theo bảng giá xấp xỉ theo tên model; chip hiển thị trên top bar và lưu trong session
  (`session.usage`).
- **Model fallback:** Settings → "Fallback models" (`Provider||model`, phân tách bằng dấu phẩy) —
  khi model chính lỗi trước khi trả lời, thử lần lượt theo thứ tự.
- **Review mode:** agent profile thứ ba (build · plan · review) — chỉ đọc code và đề xuất patch dạng
  diff, không sửa file/chạy lệnh.
- **Skills:** `.bytwcode/skills/<tên>/SKILL.md` (hoặc `<tên>.md`) được liệt kê trong system prompt
  (tên + mô tả + đường dẫn); agent đọc nguyên file khi task khớp.
- **Project memory:** kiến thức bền vững của dự án (build command, convention, pitfall) nằm trong
  `.bytwcode/memory.md` — được load như project rules mỗi session; agent được hướng dẫn tự append
  khi học được điều mới.
- **Reliability layer:** giới hạn số bước model mỗi turn (`max_steps`, mặc định 50) và loop guard
  chặn lặp y hệt một tool call quá `max_tool_repeats` lần (mặc định 3) — đặt trong Settings.
- **Capability registry + endpoint test:** mỗi provider khai báo tools/vision/reasoning (checkbox
  trong Settings) thay vì đoán theo tên model; nút **Test** gửi request 1 token để kiểm tra
  endpoint/model/auth kèm độ trễ.
- **Task Resume:** đóng app giữa turn → mở lại, banner "Resume turn" cho phép tiếp tục từ đúng chỗ
  bị ngắt (tool_use dang được đóng sạch trước khi chạy lại).
- **Ctrl+K palette:** tìm nhanh session, slash command, new chat, settings, đổi theme/ngôn ngữ.
- **Model Router (Auto/Smart):** Settings → Model router — `manual` (mặc định), `auto` (phân loại
  task explain/plan/code và đổi model tương ứng **một lần đầu turn**, không đổi giữa turn nên chi
  phí không spike), `smart` (giữ model của bạn, agent tự gọi subagent `reviewer`/`tester` kiểm tra
  chỉnh sửa trước khi tổng kết).
- **Code index (tree-sitter):** chỉ mục symbol của dự án (fn/struct/enum/trait/type cho Rust,
  class/interface/function/method cho TS-TSX-JS, class/function cho Python) lưu ở
  `<appData>/index/`, incremental theo mtime. Tool `find_symbol` (tìm khai báo, cả
  `Type::method` trong impl) và `code_refs` (ai dùng, loại trừ định nghĩa) cho agent — impact
  analysis trước khi đổi API. Build/dependency dirs bị bỏ qua.
- **File ownership:** mỗi session đang chạy giữ claim trên các file nó sửa; session khác (chạy
  song song trên cùng workspace) gọi write/edit/multi_edit trúng file bị claim sẽ bị từ chối với
  thông báo xung đột — nhiều agent không thể ghi đè nhau cùng lúc.
- **Memory provenance:** `.bytwcode/memory.md` theo schema
  `- [fact|decision|build|known-issue|preference] YYYY-MM-DD — nội dung (source)` — agent được
  hướng dẫn ghi có nguồn, không chứa secrets, sửa thay vì xếp chồng mâu thuẫn.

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
