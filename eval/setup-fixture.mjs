// Seeds the eval fixture repository: copies fixture-seed/ → fixture/, then
// git init + commit so eval scenarios can run in isolated worktrees.
// Usage: node eval/setup-fixture.mjs
import { cpSync, rmSync, existsSync, mkdirSync, writeFileSync } from "node:fs";
import { execSync } from "node:child_process";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const seed = join(here, "fixture-seed");
const fixture = join(here, "fixture");

rmSync(fixture, { recursive: true, force: true });
mkdirSync(fixture, { recursive: true });
cpSync(seed, fixture, { recursive: true });

const git = (args) => execSync(`git ${args}`, { cwd: fixture, stdio: "pipe" }).toString().trim();
git("init -q");
git('config user.email "eval@bytwcode.local"');
git('config user.name "BytwCode eval"');
writeFileSync(join(fixture, ".gitignore"), "node_modules/\n");
git("add -A");
git('commit -q -m "eval fixture seed"');
console.log("fixture ready:", fixture);
