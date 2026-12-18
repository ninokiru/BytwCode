# BytwCode

> AI coding agent cho desktop — lấy cảm hứng từ [opencode](https://github.com/anomalyco/opencode),
> viết bằng **Rust + TypeScript (Tauri 2)**.

![status](https://img.shields.io/badge/status-M0--M2_in_progress-blue)

## Kiến trúc

```
UI (React/TS)  ⇄  Tauri IPC (commands + events)  ⇄  Core (Rust)
                                                   ├─ Agent loop (nhiều bước, cancellable)
                                                   ├─ Providers: Anthropic + OpenAI-compatible
                                                   │   (OpenAI · OpenRouter · Groq · DeepSeek ·
                                                   │    Gemini · Ollama · custom API của bạn)
                                                   ├─ Tools: read · glob · grep · write · edit · bash
                                                   ├─ Permission gate (once / always / deny)
                                                   └─ Storage: appData JSON (v2: SQLite)
```

Chi tiết: [docs/DESIGN.md](docs/DESIGN.md) · Lộ trình: [docs/PLAN.md](docs/PLAN.md)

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
