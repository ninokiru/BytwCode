// CI check: no committed API keys / tokens / private keys (AGENTS.md rule 3).
// Real keys live in the app's settings + the OS keyring, never in the repo.
import { execSync } from "node:child_process";

const PATTERNS = [
  [/sk-ant-[A-Za-z0-9_\-]{20,}/, "Anthropic key"],
  [/sk-proj-[A-Za-z0-9_\-]{20,}/, "OpenAI project key"],
  [/sk-[A-Za-z0-9]{32,}/, "generic sk- key"],
  [/AKIA[0-9A-Z]{16}/, "AWS access key"],
  [/ghp_[A-Za-z0-9]{36,}/, "GitHub PAT"],
  [/github_pat_[A-Za-z0-9_]{20,}/, "GitHub fine-grained PAT"],
  [/xox[bpars]-[A-Za-z0-9\-]{10,}/, "Slack token"],
  [/AIza[0-9A-Za-z_\-]{35}/, "Google API key"],
  [/r8_[A-Za-z0-9]{20,}/, "Replicate token"],
  [/hf_[A-Za-z0-9]{30,}/, "HuggingFace token"],
  [/-----BEGIN (RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----/, "private key block"],
];

// Only scan git-tracked files, at the given ref (HEAD) — avoids node_modules
// and lets the same script run on any CI checkout.
let files;
try {
  files = execSync("git ls-files", { encoding: "utf8", maxBuffer: 16 << 20 })
    .split("\n")
    .filter(Boolean);
} catch (e) {
  console.error("git ls-files failed:", e.message);
  process.exit(1);
}

const SKIP = /\.(png|jpe?g|gif|ico|webp|woff2?|ttf|zip|exe|msi|sig|lock)$/i;
const hits = [];
for (const f of files) {
  if (SKIP.test(f)) continue;
  let content;
  try {
    content = execSync(`git show HEAD:${JSON.stringify(f)}`, {
      encoding: "utf8",
      maxBuffer: 8 << 20,
    });
  } catch {
    continue; // binary or unreadable — skip
  }
  for (const [re, label] of PATTERNS) {
    const m = content.match(re);
    if (m) hits.push(`${f}: ${label} (${m[0].slice(0, 10)}…)`);
  }
}
if (hits.length) {
  console.error("Secret scan FAILED:\n" + hits.join("\n"));
  process.exit(1);
}
console.log(`Secret scan OK (${files.length} tracked files)`);
