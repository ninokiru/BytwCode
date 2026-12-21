const assert = require("assert");
const { median } = require("./stats.js");

try {
  assert.strictEqual(median([1, 3, 2]), 2, "odd length");
  assert.strictEqual(median([4, 1, 3, 2]), 2.5, "even length must average the middle pair");
  console.log("stats tests: ALL OK");
} catch (e) {
  console.error("stats tests FAILED:", e.message);
  process.exit(1);
}
