# BytwCode — Kế hoạch thực hiện

Mô hình làm việc: **máy dev = Node only**, Rust build/check hoàn toàn trên **GitHub Actions**.
Mỗi milestone kết thúc bằng 1 bản build `.exe` tải được từ Actions artifacts.

## Milestones

### M0 — Khung dự án + CI xanh 🏗️ *(bắt đầu ngay)*
- [ ] Scaffold Tauri 2 + React/TS trong repo này
- [ ] `ci.yml`: cargo check + clippy + tsc/vite build (có cache)
- [ ] `release.yml`: build NSIS/MSI, upload artifact khi tag
- [ ] Cửa sổ app trắng mở được từ artifact CI → **chuẩn hoá vòng lặp: code → push → tải .exe**
- Ước lượng: 1 buổi

### M1 — Chat MVP (chưa có tool)
- [ ] Settings modal: CRUD providers (Anthropic / OpenAI-compatible + base URL + key + models)
- [ ] Sessions: tạo/đổi tên/xoá, lưu appData, chọn thư mục làm việc
- [ ] Chat streaming realtime + markdown + code block copy
- [ ] Chọn model theo provider, đổi model giữa chừng (tác dụng turn sau)
- Điểm kiểm tra: trả lời được câu hỏi về code, lưu lịch sử, restart app còn nguyên
- Ước lượng: 2–3 buổi

### M2 — Trở thành coding agent thật ⚡
- [ ] 6 tools: read · glob · grep · write · edit · bash (+ schema JSON đầy đủ)
- [ ] Agent loop nhiều bước (LLM gọi tool liên tiếp cho tới khi xong)
- [ ] Permission modal: Approve once / Always / Deny
- [ ] Card tool call trong thread: input, output, trạng thái, thu gọn
- [ ] Nút Stop huỷ turn giữa chừng
- Điểm kiểm tra: gợi ý *"đọc repo và viết README"* → agent tự đọc file, tự ghi file sau khi duyệt
- Ước lượng: 3–5 buổi (phần dày nhất)

### M3 — Polish trải nghiệm
- [ ] Diff view trước/sau khi edit · token/cost meter · tự đặt tên session theo tin đầu
- [ ] Xử lý lỗi provider đẹp (retry, đổi model fallback) · context truncation khi session dài
- [ ] Icon, branding installer, README sản phẩm
- Ước lượng: 2–3 buổi

### M4 — Phân phối
- [ ] GitHub Release công khai (tag `v0.1.0`) · auto-update (tauri updater)
- [ ] (tuỳ) build matrix macOS + Linux · ký số
- Ước lượng: 1–2 buổi

## Rủi ro & cách hoá giải

| Rủi ro | Hoá giải |
|---|---|
| Không có Rust local → mỗi lỗi compile phải qua CI | `ci.yml` chỉ chạy `cargo check` + cache → phản hồi 2–4 phút; code Rust viết theo module nhỏ, kiểm soát chặt |
| Tool bash Windows khác Unix | Abstraction trong `tools/bash.rs`, test trên cả `cmd` và PowerShell |
| SSE khác nhau giữa providers | Chuẩn hoá `StreamEvent` ngay từ đầu, mỗi adapter ~100 dòng, dễ test |
| API key lộ trong file config | Ghi rõ rủi ro ở DESIGN.md; v2 chuyển OS keyring |

## Việc cần từ cậu (không khẩn cấp)

1. Tạo repo GitHub (private cũng được) → tớ push code lên
2. Quyết định tên app chính thức (đang dùng tạm **BytwCode**)
