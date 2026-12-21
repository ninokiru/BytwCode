// Shared date formatting. formatDate is referenced by report.js and app.js.
function formatDate(iso) {
  const [y, m, d] = String(iso).split("-");
  if (!y || !m || !d) throw new Error("formatDate expects YYYY-MM-DD");
  return `${d}/${m}/${y}`;
}

module.exports = { formatDate };
