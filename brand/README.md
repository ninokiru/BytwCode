# Bytw — Brand Kit

> **Bytw** là thương hiệu mẹ của hệ sinh thái solo-builder: AI · Trình duyệt (Bytwina) ·
> Tools · App. **BytwCode** là sản phẩm coding agent đầu tiên mang thương hiệu này.

## Logo

**Biểu tượng:** khối lục giác cách điệu nét đen — nét gấp khúc tạo chữ **B** trên hình lục
giác, miệng mở bên phải và một ô vuông điểm nhấn ở góc dưới phải.

- Bản gốc: `brand/logo.png` (1024×1024, nền kem `#F7F8F3`, nét mực `#121212`)
- Mark cho UI (nền trong suốt, đen/trắng theo theme) + favicon — sinh bằng `node scripts/logo.mjs`:
  `src/assets/bytw-mark.png` · `src/assets/bytw-mark-light.png` · `public/bytw.png`
- Bộ icon app (Windows, macOS, iOS, Android): `npx tauri icon brand/logo.png` → `src-tauri/icons/`
- Wordmark: chữ `bytw` lowercase, đậm, system sans — chỉ dùng kèm mark, không xoay/xd

## Bảng màu

| Vai trò | Tên | Hex |
|---|---|---|
| Brand primary | Emerald | `#10A37F` |
| Brand gradient (sáng) | Mint | `#4ADE9E` |
| Brand gradient (đậm) | Deep Emerald | `#0D8A6C` |
| Nền tối (logo/app dark) | Ink | `#020409` → `#111A28` |
| Nền sáng (app) | Paper | `#FFFFFF` |
| Panel sáng | Fog | `#F9F9F7` |
| Bubble / chip | Cloud | `#F4F4F4` |
| Text chính | Charcoal | `#1F2023` |
| Text phụ | Slate | `#8E8E93` |
| Lỗi | Signal Red | `#E02E2A` |
| Chờ / chạy | Amber | `#B45309` |

Quy tắc: emerald chỉ dùng cho điểm nhấn UI (link, nút chính, trạng thái thành công) —
không tô diện rộng. Mark logo dùng mực đen trên nền kem (bản đảo trắng cho dark theme).

## Typography

- UI: system sans (`-apple-system, Segoe UI, Inter, Roboto`)
- Code / tool names / model ids: system mono (`Cascadia Code, Consolas, ui-monospace`)
- Không dùng webfont trong app (giữ bundle gọn + hoạt động offline)

## Voice & tone

- EN: ngắn gọn, chủ động, "agent" là người hành động ("BytwCode is reading the file…")
- VI: xưng "mình/bạn" thân thiện, giữ thuật ngữ kỹ thuật nguyên bản (provider, session, model)

## Cập nhật logo sau này

Thay `brand/logo.png` (1024×1024) → chạy:

```bash
node scripts/logo.mjs          # mark UI (đen/trắng) + favicon
npx tauri icon brand/logo.png  # bộ icon app
git commit -am "brand: update logo" && git tag v0.x.y && git push --tags
```
