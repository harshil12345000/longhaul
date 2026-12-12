# tiny-scheduler

Picks which jobs run next (CommonJS, no dependencies). `npm test` runs `node --test`.

## The problem

CI marks `test/scheduler.test.js` as flaky: "orders by priority" passes for some job lists and fails for others,
and "next run" fails now and then, so people press re-run until it is green. Find out what is really wrong and fix
it in `src/scheduler.js`. Do not change, skip, retry or slow down the tests.

## What the code must do

- `order(jobs)` returns a new array: the highest `priority` first; jobs with equal priority keep their input order.
  The input array is not changed.
- `nextRun(job, now)` returns the first time strictly after `now` that equals `job.startAt + k * job.everyMs` for a
  whole number `k >= 0`. Before `startAt` that is `startAt` itself. Times are in milliseconds; `everyMs` is a
  positive integer, otherwise it throws a `RangeError`.
- The scheduler never reads the real clock or random numbers: everything comes from its arguments.
