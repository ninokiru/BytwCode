const { formatDate } = require("./format.js");
const { buildSummary } = require("./summary.js");

function renderDate(iso) {
  return formatDate(iso);
}

function renderSummary(items) {
  return buildSummary(items);
}

module.exports = { renderDate, renderSummary };
