# Bytw — Brand Kit

> **Bytw** là thương hiệu mẹ của hệ sinh thái solo-builder: AI · Trình duyệt (Bytwina) ·
> Tools · App. **BytwCode** là sản phẩm coding agent đầu tiên mang thương hiệu này.

## Logo

**Biểu tượng:** chữ **B** của Bytw — nét tròn mềm, gradient emerald trên nền vuông bo
tròn tối (squircle), kèm **tia sáng** 4 cánh góc trên phải (ký ức của "Lumina" = ánh sáng,
và tuyên ngôn AI của Bytw). Vẽ 100% vector path — không font, không asset ngoài.

- Nguồn vector: `brand/logo.svg` · dùng lại cho mọi sản phẩm Bytw (đổi màu accent theo sản phẩm)
- Bản raster: `brand/logo.png` (1024×1024)
- Bộ icon app: sinh tự động bằng `npx tauri icon brand/logo.png` → `src-tauri/icons/`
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

Quy tắc: emerald chỉ dùng cho điểm nhấn (brand mark, link, nút chính, trạng thái
thành công) — không tô diện rộng.

## Typography

- UI: system sans (`-apple-system, Segoe UI, Inter, Roboto`)
- Code / tool names / model ids: system mono (`Cascadia Code, Consolas, ui-monospace`)
- Không dùng webfont trong app (giữ bundle gọn + hoạt động offline)

## Voice & tone

- EN: ngắn gọn, chủ động, "agent" là người hành động ("BytwCode is reading the file…")
- VI: xưng "mình/bạn" thân thiện, giữ thuật ngữ kỹ thuật nguyên bản (provider, session, model)

## Cập nhật logo sau này

Sửa `brand/logo.svg` → chạy:

```bash
node -e "require('sharp')('brand/logo.svg').resize(1024,1024).png().toFile('brand/logo.png')"
npx tauri icon brand/logo.png
git commit -am "brand: update logo" && git tag v0.x.y && git push --tags
```
