// CI check: no UTF-8 BOM / non-UTF-8 bytes in source files.
// AGENTS.md rule 10 — a BOM once mojibake'd the whole TopBar.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const ROOTS = ["src", "scripts", "src-tauri/src", ".github/workflows"];
const EXT = new Set([
  ".rs", ".ts", ".tsx", ".css", ".json", ".yml", ".yaml", ".md", ".mjs", ".toml", ".html",
]);
const SKIP_DIRS = new Set(["node_modules", "target", "dist", "gen", ".git"]);

const bad = [];
function walk(dir) {
  let entries;
  try {
    entries = readdirSync(dir);
  } catch {
    return;
  }
  for (const name of entries) {
    if (SKIP_DIRS.has(name)) continue;
    const p = join(dir, name);
    let st;
    try {
      st = statSync(p);
    } catch {
      continue;
    }
    if (st.isDirectory()) walk(p);
    else if (EXT.has(p.slice(p.lastIndexOf(".")))) {
      const buf = readFileSync(p);
      if (buf.length >= 3 && buf[0] === 0xef && buf[1] === 0xbb && buf[2] === 0xbf) {
        bad.push(`${p}: UTF-8 BOM detected`);
      } else {
        // Invalid UTF-8 sequence check (replacement char round-trip).
        const text = buf.toString("utf8");
        if (text.includes("\uFFFD")) {
          bad.push(`${p}: invalid UTF-8 sequence`);
        }
      }
    }
  }
}
for (const r of ROOTS) walk(r);
if (bad.length) {
  console.error("BOM/encoding check FAILED:\n" + bad.join("\n"));
  process.exit(1);
}
console.log("BOM/encoding check OK");
