"use strict";
const RATES = { ON: 13, QC: 14.975, AB: 5 };
function taxFor(cents, region) {
  if (!(region in RATES)) throw new RangeError(`unknown region ${region}`);
  return Math.floor((cents * RATES[region]) / 100 + 0.5);
}
module.exports = { taxFor };
