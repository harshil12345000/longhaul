"use strict";
// A comparator must return a negative, zero or positive number. The old one returned a boolean, which never says
// "a before b", so the result depended on the input order: that is why the test looked flaky.
function order(jobs) {
  return jobs
    .map((job, i) => ({ job, i }))
    .sort((a, b) => b.job.priority - a.job.priority || a.i - b.i)
    .map((x) => x.job);
}
function nextRun(job, now) {
  if (!Number.isInteger(job.everyMs) || job.everyMs <= 0) throw new RangeError("everyMs must be a positive integer");
  if (now < job.startAt) return job.startAt;
  const k = Math.floor((now - job.startAt) / job.everyMs) + 1;
  return job.startAt + k * job.everyMs;
}
module.exports = { order, nextRun };
