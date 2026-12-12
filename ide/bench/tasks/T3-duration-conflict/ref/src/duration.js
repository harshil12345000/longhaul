const U = { ms: 1, s: 1000, m: 60000, h: 3600000 };
function parseDuration(input) {
  if (typeof input !== "string") throw new TypeError("not a string");
  const s = input.trim(); if (!s) throw new TypeError("empty");
  if (/^\d+(\.\d+)?$/.test(s)) return Math.round(Number(s) * 1000);
  const re = /(\d+(?:\.\d+)?)\s*(ms|s|m|h)\s*/gy; let total = 0, i = 0, m;
  while (i < s.length) { re.lastIndex = i; m = re.exec(s); if (!m) throw new TypeError("bad: " + input); total += Number(m[1]) * U[m[2]]; i = re.lastIndex; }
  return Math.round(total);
}
module.exports = { parseDuration };
