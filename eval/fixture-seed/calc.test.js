// Minimal test runner: exits 1 on any failure.
const assert = require("assert");
const { sum } = require("./calc.js");

try {
  assert.strictEqual(sum([1, 2, 3]), 6, "sum([1,2,3]) must be 6");
  assert.strictEqual(sum([]), 0, "sum([]) must be 0");
  assert.strictEqual(sum([-1, 1]), 0, "sum([-1,1]) must be 0");
  console.log("calc tests: ALL OK");
} catch (e) {
  console.error("calc tests FAILED:", e.message);
  process.exit(1);
}
