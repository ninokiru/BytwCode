export type Lang = "vi" | "en";

const en = {
  tagline: "AI coding agent for your desktop",
  newChat: "+ New chat",
  noSessions: "No sessions yet",
  settings: "Settings",
  sure: "sure?",
  deleteSession: "Delete session",
  running: "running",
  waitingApproval: "waiting approval",
  stop: "■ Stop",
  noProvider: "No provider — open Settings",
  selectModel: "Select model…",
  noModelsSuffix: "(no models)",
  changeFolder: "Change working folder",
  composerIdle: "Ask anything about this codebase…",
  composerBusy: "Agent is working…",
  send: "Send",
  thinking: "Thinking…",
  you: "You",
  step1: "Add a provider in",
  step1done: "✓ Provider ready",
  step2: "New chat → pick your project folder",
  step3: "Ask anything — agent reads, edits and runs code for you",
  permTitle: "⚠ Permission required",
  permAlways: "Always allow (session)",
  permOnce: "Approve once",
  deny: "Deny",
  input: "input",
  output: "output",
  providersSection: "Providers",
  addProvider: "+ Add provider",
  defaultModel: "Default model",
  save: "Save",
  cancel: "Cancel",
  noProvidersHint:
    "No providers yet — add one to start. Tip: your custom API = kind openai + your base URL.",
  namePh: "Name (e.g. OpenRouter)",
  modelsPh: "Models, comma separated (e.g. claude-sonnet-4-5, gpt-4o)",
  apiKeyPh: "API key",
  errName: "Every provider needs a name.",
  errUnique: "Provider names must be unique.",
  copy: "Copy",
  copied: "Copied!",
  language: "Language",
  theme: "Theme",
  greeting: "What can I help with?",
  pickFolderFirst: "Pick a project folder to start",
  chip1: "Summarize this codebase",
  chip2: "Write a README",
  chip3: "Find potential bugs",
  chip4: "Write unit tests",
  welcomePick: "Welcome — what can I build for you today?",
};

const vi: { [K in keyof typeof en]: string } = {
  tagline: "AI coding agent cho desktop của bạn",
  newChat: "+ Chat mới",
  noSessions: "Chưa có session nào",
  settings: "Cài đặt",
  sure: "chắc?",
  deleteSession: "Xóa session",
  running: "đang chạy",
  waitingApproval: "chờ duyệt",
  stop: "■ Dừng",
  noProvider: "Chưa có provider — mở Cài đặt",
  selectModel: "Chọn model…",
  noModelsSuffix: "(chưa có model)",
  changeFolder: "Đổi thư mục làm việc",
  composerIdle: "Hỏi bất cứ gì về codebase này…",
  composerBusy: "Agent đang làm việc…",
  send: "Gửi",
  thinking: "Đang suy nghĩ…",
  you: "Bạn",
  step1: "Thêm provider trong",
  step1done: "✓ Provider đã sẵn sàng",
  step2: "Chat mới → chọn thư mục dự án",
  step3: "Hỏi gì cũng được — agent tự đọc, sửa và chạy code giúp bạn",
  permTitle: "⚠ Cần cấp quyền",
  permAlways: "Luôn cho phép (session)",
  permOnce: "Duyệt một lần",
  deny: "Từ chối",
  input: "input",
  output: "output",
  providersSection: "Nhà cung cấp",
  addProvider: "+ Thêm provider",
  defaultModel: "Model mặc định",
  save: "Lưu",
  cancel: "Hủy",
  noProvidersHint:
    "Chưa có provider nào — thêm một cái để bắt đầu. Mẹo: custom API của bạn = kind openai + base URL của bạn.",
  namePh: "Tên (vd: OpenRouter)",
  modelsPh: "Models, phân tách bằng dấu phẩy (vd: claude-sonnet-4-5, gpt-4o)",
  apiKeyPh: "API key",
  errName: "Mỗi provider cần có tên.",
  errUnique: "Tên provider không được trùng nhau.",
  copy: "Sao chép",
  copied: "Đã sao chép!",
  language: "Ngôn ngữ",
  theme: "Giao diện",
  greeting: "Hôm nay cần mình giúp gì?",
  pickFolderFirst: "Chọn thư mục dự án để bắt đầu",
  chip1: "Đọc codebase và tóm tắt",
  chip2: "Viết README",
  chip3: "Tìm bug tiềm ẩn",
  chip4: "Viết unit test",
  welcomePick: "Chào cậu — hôm nay muốn mình xây gì?",
};

export const dict: Record<Lang, typeof en> = { en, vi };
export type T = typeof en;

export function detectLang(): Lang {
  try {
    const saved = localStorage.getItem("bytw.lang");
    if (saved === "vi" || saved === "en") return saved;
  } catch {
    /* ignore */
  }
  return navigator.language?.toLowerCase().startsWith("vi") ? "vi" : "en";
}

export function persistLang(lang: Lang) {
  try {
    localStorage.setItem("bytw.lang", lang);
  } catch {
    /* ignore */
  }
}
