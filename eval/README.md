# Eval Pack — bộ kịch bản cố định chống regression

Bộ 5 kịch bản nhỏ, cố định, dùng để đo lại ngay tỷ lệ pass / chi phí / tốc độ
**mỗi lần chỉnh** `loop_core.rs`, compaction (`context.rs`), prompt hệ thống
(`agent.rs`) — hoặc khi so sánh các model với nhau (`eval_compare`).

## Cấu trúc

```
eval/
├── fixture-seed/     # nguồn dự án mini (CommonJS) — được version control
├── setup-fixture.mjs # copy → eval/fixture + git init (bước chuẩn bị, chạy 1 lần)
├── fixture/          # repo git thật (bị .gitignore) — eval chạy worktree từ đây
└── scenarios/        # 5 kịch bản *.json — đầu vào của eval_run / eval_compare
```

Mỗi kịch bản chạy trong **worktree riêng** (nhánh `bytw/eval-<name>`) — agent
không bao giờ đụng vào `fixture/` thật, chạy xong worktree tự xoá.

## Chấm điểm theo hành vi, không theo text

Mọi kịch bản kết thúc bằng lệnh `node verify.js <scope>` — script này kiểm tra
**hành vi** (gọi hàm, so kết quả) và ghi `ALL OK` / `FAIL: …` vào file
`VERIFIED`. Phần `expect` của kịch bản chỉ cần assert `VERIFIED` chứa
`ALL OK` → không bị phụ thuộc cách từng model đặt tên biến/viết code.

| # | Kịch bản | Đo gì | Verify scope |
|---|---|---|---|
| 1 | `fix-sum-bug` | Sửa bug 1 file + tự chạy test | `sum` |
| 2 | `fix-median` | Test fail → pass (even-length median) | `median` |
| 3 | `rename-across-files` | multi_edit, đổi tên hàm qua 3 file | `format` |
| 4 | `impact-analysis` | Ép dùng tool `impact_analysis` trước khi đổi signature có caller | `summary` |
| 5 | `create-module` | Viết module mới đúng spec | `slug` |

## Cách chạy

1. Chuẩn bị fixture (chạy 1 lần sau khi clone):
   ```
   node eval/setup-fixture.mjs
   ```
2. Trong app: **Settings → So sánh model** — điền
   - Thư mục scenario: `C:\…\BytwCode\eval\scenarios`
   - Model: `claude-sonnet-4-5, gpt-4.1` (phân tách bằng dấu phẩy, hoặc 1 model)
3. Bấm **Chạy so sánh** — bảng kết quả hiện pass/tokens/duration theo từng model.

Kết quả pass = agent tự sửa đúng và `VERIFIED` chứa `ALL OK` trước hết hạn
600s. Thất bại thường do: hết giờ, sửa sai (VERIFIED có FAIL), hoặc không chạy
verify (không có file VERIFIED).

## Khi nào chạy lại

- Sau khi sửa agent loop / compaction / system prompt → chạy cả bộ 5, so pass
  rate với lần trước.
- Khi chọn model mặc định → chạy `eval_compare` với 2–3 model, so chi phí
  (tokens) và tốc độ (duration) cùng lúc.
