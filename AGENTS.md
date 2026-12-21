# AGENTS.md — BytwCode

> File này dành cho **AI coding agent** (BytwCode, Claude Code, opencode, Cursor…)
> làm việc trong repo. Đọc TOÀN BỘ file trước khi sửa bất kỳ thứ gì. Bỏ qua các
> quy tắc ở đây = code bị reverted.

Ngôn ngữ làm việc: code/comment **tiếng Anh**, text UI **song ngữ VI/EN** qua
`src/i18n.ts`, docs giải thích cho owner có thể dùng tiếng Việt.

---

## 1. Dự án là gì

**BytwCode** — desktop AI coding agent (kiểu opencode / Claude Code), Tauri 2 app:

- **Rust core** (`src-tauri/src/`): agent loop, LLM providers, tools, sessions,
  checkpoints, MCP client, model router, context engine.
- **React/TS UI** (`src/`): webview, chỉ là client — mọi logic qua IPC.
- **GitHub Actions** build toàn bộ: máy dev **không có Rust**, không compile local.

Product name: `BytwCode`. Thương hiệu: `Bytw`. Identifier: `com.bytw.code`
(**không đổi** — đổi là mất app data người dùng).

## 2. Bản đồ code — sửa gì ở đâu

### Rust (`src-tauri/src/`)

| Module | Trách nhiệm | Lưu ý khi sửa |
|---|---|---|
| `lib.rs` | Builder, `AppState`, `generate_handler!` | Command mới **phải** đăng ký ở đây |
| `models.rs` | Mọi struct serde (Session, Message, Block, Settings, SessionUsage…) | **IPC contract** — mirror với `src/types.ts` |
| `agent.rs` | Agent loop, streaming, permission gate, checkpoint hooks | File lớn + nhạy cảm; đọc kỹ trước khi sửa |
| `agents.rs` | Profiles build/plan/review + subagent defs | Thêm agent mới = thêm def, không hard-code |
| `commands.rs` | Mọi `#[tauri::command]` | Async + `State<'_, T>` → phải trả `Result<_, String>` |
| `providers/` | `mod.rs` (StreamEvent, SseBuffer), `anthropic.rs`, `openai.rs` | Adapter mới chỉ cần map vào 2 chuẩn có sẵn |
| `tools/` | `mod.rs` (registry + schemas), `fs.rs`, `bash.rs`, `net.rs` | Tool mới: thêm def + match trong `execute()` |
| `store.rs` | Đọc/ghi JSON (settings, sessions) — atomic write | Ghi luôn qua `atomic_write`, không ghi trực tiếp |
| `project.rs` | AGENTS.md / rules / memory / check-command | Nạp vào system prompt mỗi turn |
| `router.rs` | Model router (auto/smart) | |
| `index.rs` | Tree-sitter symbol index | |
| `checkpoint.rs` | Snapshot file trước tool ghi | Refuse restore khi session đang `busy_sessions` |
| `journal.rs` | Tool-call journal (resume an toàn) | |
| `compact.rs` | `/compact` — tóm tắt lịch sử | |
| `mcp.rs` | MCP client | |
| `secrets.rs` | Secrets store | **Không bao giờ** log giá trị secret |
| `git.rs` | Git ops cho panel | |
| `capabilities.rs` | Model capability registry | |

### Frontend (`src/`)

| File | Trách nhiệm |
|---|---|
| `store.ts` | Zustand store + mọi `invoke()` + mọi `listen()` — **trung tâm IPC phía UI** |
| `types.ts` | Mirror của `models.rs` — đổi models.rs phải đổi đây |
| `styles.css` | Toàn bộ design. Tokens ở `:root` / `:root[data-theme="dark"]` |
| `i18n.ts` | Mọi chữ UI (VI/EN) — **không hard-code text** trong component |
| `components/Chat.tsx` | Thread + composer + welcome + slash/@-menu |
| `components/ModelPicker.tsx` | Dropdown chọn model (searchable) |
| `components/Icon.tsx` | Icon stroke — icon mới phải thêm name + path ở đây |
| `components/ToolCard.tsx` | Card tool call + diff view |
| `components/ErrorBoundary.tsx` | Bọc crash — đừng tháo ra |

## 3. IPC contract (bất biến)

### Commands (UI → Rust) — 42+ cái, JS dùng camelCase, Rust snake_case

`get_settings` · `save_settings` · `list_sessions` · `get_session` ·
`create_session(cwd?)` · `delete_session` · `rename_session` · `set_session_cwd` ·
`send_message(sessionId, text, provider?, model?, agent?, attachments?)` ·
`cancel_turn` · `respond_permission(id, approve, always)` · `revoke_grant` ·
`list_agents` · `pick_folder` · `list_commands` · `suggest_files` ·
`read_workspace_file` · `compact_session` · `list_checkpoints` ·
`restore_checkpoint` · `git_status` · `git_diff` · `git_log` · `git_commit` ·
`git_branch` · `git_create_branch` · `git_is_repo` · `test_provider` ·
`fetch_models` · `resume_turn` · `hide_session` · `export_session` · `check_update` · `download_and_install_update`

### Events (Rust → UI), payload luôn có `session` (trừ settings-level)

| Event | Payload | Ý nghĩa |
|---|---|---|
| `agent://token` | `{session, delta}` | Stream text |
| `agent://reasoning` | `{session, delta}` | Extended thinking |
| `agent://tool-start` | `{session, id, name, input}` | Bắt đầu tool |
| `agent://tool-end` | `{session, id, output, is_error}` | Kết quả tool |
| `agent://message-complete` | `{session, message}` | Message đã persist (mọi role) |
| `agent://status` | `{session, state}` | `running/waiting_permission/idle/error/cancelled` |
| `agent://usage` | `{session, usage, model, step_*}` | Token/cost sau mỗi request |
| `agent://todos` | `{session, todos}` | Todo list thay đổi |
| `agent://context-diagnostics` | `{session, system_tokens, tool_tokens, history_tokens, limit, output_reserve, pct, dropped, exact}` | Snapshot sử dụng context mỗi step |
| `agent://permission-request` | `{id, session, tool, input, summary}` | Hỏi duyệt |
| `agent://task-progress` | `{session, …}` | Subagent báo tiến độ |
| `agent://error` | `{session, message}` | Lỗi turn |

**Quy tắc:** thêm event/command mới = sửa CẢ 2 phía + `src/types.ts` trong cùng
1 commit. Danh sách event/command ở §3 phải được cập nhật theo.

## 4. Quy trình build & test

```bash
# Frontend (máy dev bình thường)
npm install
npm run build     # tsc strict + vite — PHẢI pass 0 lỗi trước khi commit
npm run dev       # preview UI tại http://localhost:1420 (invoke lỗi là bình thường)

# Rust — KHÔNG compile local (không có toolchain)
# → cargo check/clippy chạy trên GitHub Actions, lỗi được post thành issue
```

Khi CI fail ở bước Rust: đọc issue "CI errors @ <sha>" (workflow tự tạo),
sửa, commit lại với `fix:`. Đừng tưởng "chắc chạy được" — kiểm tra bằng CI.

## 5. Quy trình release (quan trọng — đọc kỹ)

- **Semver** (`tauri.conf.json` + `package.json` + `Cargo.toml`, luôn đồng bộ)
  chỉ nâng khi **owner yêu cầu rõ ràng**. Không bao giờ tự bump.
- Mã ngày `B<DDMMYY>` tự sinh lúc build. Tag = `v<semver>-B<DDMMYY>-<N>-beta` — N là số build trong ngày, tăng dần (không tái sử dụng số đã dùng). Cùng ngày chỉ tự build 1 lần; lần sau cần rebuild thì xoá release hôm đó hoặc chạy tay workflow.
  1 build — workflow tự skip nếu đã có release publish cho `v<semver>-B<hôm nay>`.
  đáng kể vào đó theo format `Highlights / [Add] / [Change] / [Fixed]`.
- Releases publish non-draft, marked beta/prerelease.

## 6. CẤM (vi phạm = revert + report lên owner)

1. **CẤM bump semver / đổi productName / đổi identifier** mà không có lệnh owner.
2. **CẤM `git push --force`, xoá tag/release, rewrite history** trên `main`.
3. **CẤM commit API key, token, secret** vào bất kỳ file nào (key nằm trong
   `settings.json` của app — ngoài repo).
4. **CẤM giữ `std::sync::MutexGuard` qua `.await`** (deadlock toàn app).
5. **CẤM đặt hook React sau early `return`** — từng làm trắng màn hình toàn app
   (React #310). Mọi hook chạy vô điều kiện, đặt trên cùng của function.
6. **CẤM hard-code text UI** trong `.tsx` — mọi chữ qua `useT()` / `i18n.ts`.
7. **CẤM sửa `dist/`, `src-tauri/target/`, `src-tauri/gen/`** (generated).
8. **CẤM thêm dependency Rust/npm mới** mà không build thử qua CI (Windows-first).
9. **CẤM emit event không có `session`** hoặc đổi tên field serde (phá contract §3).
10. **CẤM lưu file `.rs`/`.tsx` với BOM / encoding khác UTF-8** (từng làm hỏng
    toàn TopBar — mojibake).
11. **CẤM chạy lệnh phá hoại** trên máy dev (`rm -rf` ngoài project, đổi registry,
    tắt process của user khác, cài driver…).
12. **CẤM sửa `AGENTS.md`/`CHANGELOG.md` để xoá quy tắc** — chỉ được bổ sung,
    và phải có lý do trong commit message.

## 7. Công thức (recipes) — làm đúng lần đầu

### Thêm tool mới
1. `src-tauri/src/tools/mod.rs`: thêm `ToolDef` (name, description, **JSON Schema
   đầy đủ**) vào `definitions()` + match trong `execute()`.
2. Tool ghi/sửa/xoá → thêm vào `is_gated()` (permission ask).
3. Output luôn qua `cap_output` (~30KB). Lỗi trả `Err(String)` thân thiện.
4. Frontend `ToolCard.tsx`: thêm icon (nếu muốn) — không bắt buộc.

### Thêm command IPC
1. `commands.rs`: `#[tauri::command] pub async fn ...` → `Result<T, String>`.
2. `lib.rs`: đăng ký trong `generate_handler!`.
3. `store.ts`: thêm action dùng `invoke("...", { camelCaseArgs })`.
4. `src/types.ts`: mirror type nếu có payload mới.

### Thêm event
1. Rust: `emit(&app, "agent://tên-mới", json!({...}))` — payload có `session`.
2. `store.ts`: `listen<T>("agent://tên-mới", …)` trong `init()` (một chỗ duy nhất).
3. Cập nhật bảng §3 + `DESIGN.md`.

### Sửa UI/theme
1. Màu/font/spacing → chỉ sửa **CSS variables** trong `styles.css` (`:root` + dark).
2. Text → `i18n.ts` (cả EN lẫn VI cùng lúc).
3. Icon mới → `Icon.tsx` (name + `<path>`), rồi dùng `<Icon name="…" />`.
4. Kiểm tra cả 2 theme: bấm toggle 🌙, không được vỡ layout ở dark.

## 8. Checklist trước khi kết thúc task

- [ ] `npm run build` pass 0 lỗi (tsc strict bắt unused/any)
- [ ] Không có hook sau early return (grep các `return` trong component mình sửa)
- [ ] Text mới có cả EN + VI trong `i18n.ts`
- [ ] Đổi `models.rs` → đã mirror `types.ts` (+ ngược lại)
- [ ] Command/event mới → đã đăng ký + đã cập nhật §3
- [ ] Không commit file version bump nếu owner không yêu cầu
- [ ] `CHANGELOG.md` có mục ghi nhận thay đổi đáng kể
- [ ] Commit message dạng `type: mô tả ngắn` (feat/fix/ci/chore/release/docs)
- [ ] Đã push và **chờ CI xanh** trước khi báo "xong"

## 9. Pitfalls đã từng gặp (học từ vết)

- `Option::map` với closure trả Option → `Option<Option<T>>`; dùng `and_then`.
- `tokio::time::timeout` nhận `Duration`, không nhận `u64`.
- Windows runner của Actions: `run:` mặc định **PowerShell** — bước dùng
  `date`/`awk`/heredoc phải khai `shell: bash` (từng làm Release fail).
- File lưu BOM/kencoding sai → mojibake toàn TopBar; luôn lưu UTF-8 không BOM.
- Streaming tool_use: Anthropic gửi `input_json_delta` theo `index`, OpenAI gửi
  `tool_calls[].function.arguments` theo `index` — chuẩn hoá qua `StreamEvent`,
  đừng parse riêng lẻ ở agent loop.
- Tắt app giữa turn → `resume_turn` dựa vào `journal.rs`; đừng bypass.
- `estimate_cost_usd` là ước lượng theo prefix model — đừng dùng để billing thật.

## 10. Khi không chắc

- Đọc `docs/DESIGN.md` (kiến trúc) và `docs/PLAN.md` (roadmap).
- Hỏi owner thay vì đoán — đặc biệt với: version, release, xoá dữ liệu,
  đổi contract IPC, thêm provider lớn.
- Làm ít, đúng, có kiểm chứng (CI) > làm nhiều mà hỏng.
