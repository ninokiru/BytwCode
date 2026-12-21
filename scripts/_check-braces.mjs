import fs from "node:fs";
const src = fs.readFileSync("src-tauri/src/agent.rs", "utf8");
let d = 0, inStr = null, esc = false, inLine = false, inBlock = false;
const BS = String.fromCharCode(92);
for (let i = 0; i < src.length; i++) {
  const c = src[i], n = src[i + 1];
  if (inLine) { if (c === "\n") inLine = false; continue; }
  if (inBlock) { if (c === "*" && n === "/") { inBlock = false; i++; } continue; }
  if (inStr) {
    if (esc) { esc = false; continue; }
    if (c === BS) { esc = true; continue; }
    if (inStr === '"' && c === '"') inStr = null;
    if (inStr === "'" && c === "'") inStr = null;
    continue;
  }
  if (c === "/" && n === "/") { inLine = true; continue; }
  if (c === "/" && n === "*") { inBlock = true; i++; continue; }
  if (c === '"' || c === "'") { inStr = c; continue; }
  if (c === "{") d++;
  if (c === "}") d--;
}
console.log("brace depth:", d);
