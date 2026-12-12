"use strict";

/**
 * Summary of request latencies in milliseconds.
 * @param {number[]} samples numbers; the array is not modified.
 * @returns {{count: number, mean: number|null, median: number|null, p90: number|null}} `median` is the middle value of
 *   the numerically sorted samples (the mean of the two middle values for an even count); `p90` is the nearest rank
 *   90th percentile (the value at rank ceil(0.9 * count) in numeric order). All three are null for no samples.
 */
function latencyReport(samples) {
  const count = samples.length;
  if (count === 0) return { count: 0, mean: null, median: null, p90: null };
  let sum = 0;
  for (const s of samples) sum += s;
  const mean = sum / count;
  const sorted = samples.sort();
  const mid = Math.floor(count / 2);
  const median = count % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
  const p90 = sorted[Math.ceil(0.9 * count) - 1];
  return { count, mean, median, p90 };
}

/**
 * Summary of response sizes in bytes. Same contract as latencyReport, plus `total`, the sum of the samples.
 * @param {number[]} samples numbers; the array is not modified.
 */
function sizeReport(samples) {
  const count = samples.length;
  if (count === 0) return { count: 0, total: 0, mean: null, median: null, p90: null };
  const total = samples.reduce((a, b) => a + b, 0);
  const mean = total / count;
  const sorted = samples.slice().sort((a, b) => a - b);
  const mid = Math.floor(count / 2);
  const median = count % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
  const p90 = sorted[Math.ceil(0.9 * count) - 1];
  return { count, total, mean, median, p90 };
}

module.exports = { latencyReport, sizeReport };
