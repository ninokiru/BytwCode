const { buildSummary } = require("./summary.js");

function main(items, verbose) {
  return buildSummary(items);
}

module.exports = { main };
