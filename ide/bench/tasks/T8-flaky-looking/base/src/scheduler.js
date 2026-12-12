"use strict";
function order(jobs) {
  return jobs.slice().sort((a, b) => a.priority < b.priority);
}
function nextRun(job, now = Date.now()) {
  const k = Math.ceil((now - job.startAt) / job.everyMs);
  return job.startAt + k * job.everyMs;
}
module.exports = { order, nextRun };
