// Statistics helpers. median() is wrong for even-length arrays.
function median(numbers) {
  const sorted = [...numbers].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  if (sorted.length % 2 === 1) return sorted[mid];
  return sorted[mid]; // BUG: even length must average the two middle values
}

module.exports = { median };
