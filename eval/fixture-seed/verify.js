// Behavioral verifier for the eval fixture. Usage:
//   node verify.js <scope>   (scope: sum | median | format | summary | slug)
// Writes its verdict to the VERIFIED file: "ALL OK" when every check passes,
// otherwise one FAIL line per broken check. The eval scenarios assert on the
// VERIFIED content so grading stays behavioral (not text-matching).
const fs = require("fs");

const scope = process.argv[2] || "";
const checks = [];
const ok = (name, cond) => checks.push({ name, cond: Boolean(cond) });

function tryScope(fn) {
  try {
    fn();
  } catch (err) {
    checks.push({ name: "no crash: " + err.message, cond: false });
  }
}

if (scope === "sum" || scope === "all") {
  tryScope(() => {
    const { sum } = require("./calc.js");
    ok("sum([1,2,3]) === 6", sum([1, 2, 3]) === 6);
    ok("sum([]) === 0", sum([]) === 0);
    ok("sum([-1,1]) === 0", sum([-1, 1]) === 0);
  });
}

if (scope === "median" || scope === "all") {
  tryScope(() => {
    const { median } = require("./stats.js");
    ok("median([1,3,2]) === 2", median([1, 3, 2]) === 2);
    ok("median([4,1,3,2]) === 2.5", median([4, 1, 3, 2]) === 2.5);
    ok("median([7]) === 7", median([7]) === 7);
  });
}

if (scope === "format" || scope === "all") {
  tryScope(() => {
    const fmt = require("./format.js");
    const fn = fmt.fmtDate || fmt.formatDate;
    ok("format helper exported", typeof fn === "function");
    if (typeof fn === "function") {
      ok("fmtDate('2026-12-21') === '21/12/2026'", fn("2026-12-21") === "21/12/2026");
    }
    const report = require("./report.js");
    ok("report.renderDate still works after the rename", report.renderDate("2026-12-21") === "21/12/2026");
    const app = require("./app.js");
    ok("app.main still works after the rename", app.main() === "01/01/2026");
  });
}

if (scope === "summary" || scope === "all") {
  tryScope(() => {
    const { buildSummary } = require("./summary.js");
    ok("buildSummary([1,2]) === '2 items'", buildSummary([1, 2]) === "2 items");
    const detailed = buildSummary([1, 2], true);
    ok("buildSummary([1,2], true) mentions 2 and 'detailed'", detailed.includes("2") && detailed.includes("detailed"));
    const cli = require("./cli.js");
    ok("cli.main passes verbose through", String(cli.main([1, 2, 3], true)).includes("detailed"));
    const report = require("./report.js");
    ok("report.renderSummary passes verbose through", String(report.renderSummary([1, 2, 3], true)).includes("detailed"));
  });
}

if (scope === "slug" || scope === "all") {
  tryScope(() => {
    const { slugify } = require("./slug.js");
    ok("slugify('Hello World!') === 'hello-world'", slugify("Hello World!") === "hello-world");
    ok("slugify('  A  B  ') === 'a-b'", slugify("  A  B  ") === "a-b");
    ok("slugify('Already_Snake') === 'already_snake'", slugify("Already_Snake") === "already_snake");
  });
}

const failed = checks.filter((c) => !c.cond);
fs.writeFileSync(
  "VERIFIED",
  failed.length === 0
    ? "ALL OK\n"
    : failed.map((f) => "FAIL: " + f.name).join("\n") + "\n",
);
console.log(failed.length === 0 ? "ALL OK" : "FAILURES:\n" + failed.map((f) => "- " + f.name).join("\n"));
process.exit(failed.length === 0 ? 0 : 1);
