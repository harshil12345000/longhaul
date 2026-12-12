"use strict";
const { mean, median, percentile, sum } = require("./stats.js");

/**
 * Summary of request latencies in milliseconds.
 * @param {number[]} samples numbers; the array is not modified.
 * @returns {{count: number, mean: number|null, median: number|null, p90: number|null}} `median` is the middle value of
 *   the numerically sorted samples (the mean of the two middle values for an even count); `p90` is the nearest rank
 *   90th percentile (the value at rank ceil(0.9 * count) in numeric order). All three are null for no samples.
 */
function latencyReport(samples) {
  return { count: samples.length, mean: mean(samples), median: median(samples), p90: percentile(samples, 90) };
}

/**
 * Summary of response sizes in bytes. Same contract as latencyReport, plus `total`, the sum of the samples.
 * @param {number[]} samples numbers; the array is not modified.
 */
function sizeReport(samples) {
  return { count: samples.length, total: sum(samples), mean: mean(samples), median: median(samples), p90: percentile(samples, 90) };
}

module.exports = { latencyReport, sizeReport };
