# Nghiên cứu tham khảo — 6 agent harness

> Bài học rút ra cho BytwCode từ: Goose · OpenHands · Cline · Aider · Codex CLI · Qwen Code.
> Mục tiêu: chỉ giữ những pattern **áp dụng được cho desktop solo app** — không copy kiến
> trúc server/sandbox thừa.

## Bảng định hướng

| Thành phần BytwCode | Nguồn tham khảo chính | Trạng thái |
|---|---|---|
| Context Engine, Repo Map | **Aider**, Pi | Đang có nền; nâng cấp ranking + budget động |
| Permission presets, sandbox | **Codex CLI**, Cline | Chưa có presets — P1 |
| Auto-approve theo category | **Cline** | Có auto risk-classifier; mở rộng theo category |
| Subagents | OpenHands, Goose, **Qwen Code** | Có; thêm `fork` type |
| MCP / Extensions | Goose, Cline | Có MCP client + server mode |
| Session / execution workflow | OpenHands, Codex CLI | Journal + resume đã có |
| LLM-judged permission | Qwen Code | Heuristic-only — tùy chọn nâng cấp |

---

## 1. Aider — Context Engine & Repo Map (ưu tiên cao nhất)

Aider build repo map bằng graph ranking thay vì đếm symbol:

- **File = node, dependency = edge**: `referencer → definer`, trọng số =
  `num_refs × hệ số`. Hệ số: file đang trong chat ×50, identifier private
  (bắt đầu `_`) ×0.1, `sqrt(num_refs)` để tần suất cao không lấn át.
- **PageRank có personalization** — vector cá nhân hóa theo file đang thảo
  luận, tính lại mỗi turn. Map thay đổi theo ngữ cảnh, không phải static.
- **Budget động**: mặc định ~1k tokens, tự **mở rộng khi chưa có file nào
  được nạp vào chat** (cần thấy cả repo), thu hẹp khi đã có context cụ thể.
- Map chỉ chứa **identifiers quan trọng nhất** (kèm chữ ký), không dump mọi symbol.

**Áp dụng vào BytwCode:**
1. `index.rs` đã có `code_refs` → build MultiDiGraph `referencer → definer`
   từ refs, weight theo công thức trên. Rank bằng PageRank (petgraph không có
   sẵn PageRank — tự viết power-iteration ~50 dòng, đủ dùng cho 6k file).
2. Personalization: + boost cho thư mục/file đang được chat nhắc tới (grep
   tên file trong messages gần nhất).
3. `repo_map(app, cwd, max_chars)` → đổi `max_chars` thành tỉ lệ của history
   budget: 2% cơ sở, tự giãn tới 6% khi history trống (đầu phiên).

## 2. Codex CLI — Sandbox & Approval (Rust, cùng stack)

Điểm hay nhất: **tách bạch 2 tầng** mà đừng bao giờ gộp:

- **Sandbox mode** (kỹ thuật): `read-only` / `workspace-write` (mặc định
  network off) / `full-access`. Thực thi bởi OS, không phải lời hứa của model.
- **Approval policy** (ux): `untrusted` (mọi lệnh hỏi) / `on-request` /
  `on-failure` / `never`. Độc lập với sandbox mode.

**Áp dụng:** BytwCode đang có nửa "approval policy" (gate + blocklist +
auto risk classifier) nhưng thiếu **permission presets**. Đề xuất Settings:
`Read-only` (plan agent, mọi gated tool hỏi) · `Workspace` (default, hiện tại)
· `Full auto` (auto risk-classifier + allowlist mở rộng, vẫn hỏi destructive).
Map preset → `{permission_mode, bash_allowlist, allow_outside_workspace}` 1
lần, user đừng phải chỉnh 3 trường rời. Cũng giữ mô hình "trust directory"
(đã có `trusted_projects` ✓).

## 3. Cline — Auto-approve theo category

- Auto Approve là **toggle theo category**: đọc files / sửa files / lệnh safe /
  lệnh tất cả / browser / MCP — và *"all files"* chỉ có tác dụng khi base
  toggle bật (layered, không xuyên workspace).
- OS notification khi cần duyệt **và khi lệnh auto-approved chạy quá 30s**.

**Áp dụng:** Nâng `global_grants` từ danh sách tool-name rời rạc thành
**category grants**: `read` · `edit` · `bash_safe` · `bash_all` · `mcp` —
check trong gate thành 1 lookup category. Giữ per-tool/per-scope grant chi
tiết như hiện tại (category chỉ là lớp "always").
Notification "job chạy lâu" đã có nền (jobs registry có state) — thêm emit
sau 30s khi bash_bg vẫn running.

## 4. Goose — Extension trait & subagent policy

- Mọi tool (built-in lẫn third-party) đi qua **1 Extension trait duy nhất**
  (`name/description/instructions/tools/status/call_tool`) — built-in chỉ là
  "in-process MCP".
- **Subagents chỉ bật ở auto permission mode**, tắt ở manual (tránh subagent
  chạy vụng trong lúc user duyệt từng bước).
- Recipes = prompt template có tham số ≈ skills của BytwCode (đã có ✓).

**Áp dụng:** (a) thêm `instructions` tùy chọn cho MCP server config → inject
1 đoạn vào system prompt khi server bật (goose pattern, vài dòng); (b) cân
nhắc tắt `task` tool khi `permission_mode = "ask"` và user chưa grant —
hiện subagent chỉ chạy tool đã granted ✓ (đúng hướng Goose), giữ nguyên.

## 5. OpenHands — Orchestration

- **EventStream append-only** làm xương sống: mọi action/observation đi qua
  1 event bus, state = reduce(event log) → recovery/inspect miễn phí.
- Runtime sandbox per-conversation — kiến trúc server, **không cần** cho
  desktop solo.
- Microagents = knowledge được trigger theo repo ≈ AGENTS.md + skills (đã có ✓).

**Áp dụng:** Hướng đi dài hạn: mở rộng `journal.rs` thành event log đầy đủ
(message events + tool events + permission events) để audit/replay/UI
time-travel. Không làm bây giờ — ghi lại làm P2.

## 6. Qwen Code — Permission được LLM phán xét + Fork subagent

- **AUTO permission mode dùng LLM judge**: model phụ phân loại từng lệnh
  (rẻ, nhanh) thay vì chỉ rule-based. Fallback về rule khi judge lỗi.
- **`subagent_type: "fork"`**: subagent kế thừa toàn bộ hội thoại parent,
  chạy background — hữu ích cho "tiếp tục nghiên cứu mà không chiếm chat".
- Dynamic workflows (model viết JS orchestration) / Agent Arena — thú vị
  nhưng overkill + rủi ro security cho solo app: **không theo**.

**Áp dụng:** (a) tầng "LLM judge" cho `permission_mode = "auto"`: khi
heuristic trả Medium (không rõ ràng), hỏi model fast một yes/no — cache kết
quả theo command prefix; (b) `task` tool thêm `subagent_type: "fork"` —
chạy 1 turn với history hiện tại, output trả về như tool result.

---

## Thứ tự đề xuất (sau khi Context Engine P0/P1 hoàn tất)

1. **P1 — Permission presets** (Codex): 3 preset map sẵn settings.
2. **P1 — Category grants** (Cline): `read/edit/bash_safe/bash_all/mcp`.
3. **P2 — Repo map graph ranking** (Aider): refs → graph → PageRank +
   personalization + dynamic budget.
4. **P2 — Fork subagent** (Qwen): `subagent_type: "fork"`.
5. **P2 — LLM-judged auto permission** (Qwen): tier 2 sau heuristic.
6. **P3 — MCP server instructions** (Goose), long-job notification (Cline),
   full event log (OpenHands).
