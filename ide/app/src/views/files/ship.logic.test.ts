import { test } from "node:test";
import assert from "node:assert/strict";
import { prBlock, prBody, prTitle, throwAwayBlock, throwAwayText } from "./ship.logic.ts";

test("throw away only for longhaul branches that are not checked out", () => {
  assert.equal(throwAwayBlock("longhaul/a", "main"), null);
  assert.match(throwAwayBlock("longhaul/a", "longhaul/a") ?? "", /Switch the folder/);
  assert.match(throwAwayBlock("feature/x", "main") ?? "", /Only work Longhaul started/);
  assert.match(throwAwayBlock(null, "main") ?? "", /not on a branch/);
});

test("open a PR needs gh, a sign in and a branch that is not main", () => {
  assert.equal(prBlock("longhaul/a", { installed: true, logged_in: true }), null);
  assert.equal(prBlock("longhaul/a", { installed: true, logged_in: null }), null);
  assert.match(prBlock("longhaul/a", { installed: false, logged_in: null }) ?? "", /Install/);
  assert.match(prBlock("longhaul/a", null) ?? "", /Install/);
  assert.match(prBlock("longhaul/a", { installed: true, logged_in: false }) ?? "", /Sign in/);
  assert.match(prBlock("main", { installed: true, logged_in: true }) ?? "", /main line/);
});

test("PR title comes from the newest commit, else the branch", () => {
  assert.equal(prTitle("longhaul/x", "Fix the cart badge"), "Fix the cart badge");
  assert.equal(prTitle("longhaul/night-run-12", null), "Night run 12");
  assert.equal(prTitle("longhaul/x", "a".repeat(100)).length, 72);
});

test("PR body lists files and caps the list", () => {
  assert.match(prBody(["a.ts", "b.ts"]), /Files changed \(2\):\n- a\.ts\n- b\.ts/);
  const many = Array.from({ length: 35 }, (_, i) => `f${i}.ts`);
  assert.match(prBody(many), /- and 5 more$/);
  assert.equal(prBody([]), "Opened from Longhaul.\n");
});

test("throw away text names the branch, the count and the undo window", () => {
  assert.match(throwAwayText("longhaul/a", 3), /longhaul\/a and its 3 saved steps of work/);
  assert.match(throwAwayText("longhaul/a", 1), /1 saved step of work/);
  assert.match(throwAwayText("longhaul/a", 0), /no saved work of its own/);
  assert.match(throwAwayText("longhaul/a", null), /all the work saved on it/);
  assert.match(throwAwayText("longhaul/a", 2), /8 seconds to undo/);
});

// ---- PR and CI status line ----
import { PR_POLL_MS, checksText, failingChecks, prGlyph, prSummary, reviewText, shouldPollPr, type PrStatusLike } from "./ship.logic.ts";

function pr(over: Partial<PrStatusLike> = {}): PrStatusLike {
  return {
    number: 12,
    url: "https://github.com/o/r/pull/12",
    state: "open",
    draft: false,
    mergeable: true,
    review: "requested",
    checks: {
      passing: 2, failing: 1, pending: 0, total: 3,
      items: [
        { name: "test", state: "failing", url: "https://ci/2" },
        { name: "build", state: "passing", url: "https://ci/1" },
        { name: "lint", state: "passing", url: null },
      ],
    },
    ...over,
  };
}

test("the PR line reads like a sentence", () => {
  assert.equal(prSummary(pr()), "PR #12 · 2 of 3 checks passing · review requested");
  assert.equal(prSummary(pr({ review: "approved", checks: { passing: 3, failing: 0, pending: 0, total: 3, items: [] } })), "PR #12 · all 3 checks passing · approved");
  assert.equal(prSummary(pr({ review: "none", checks: { passing: 0, failing: 0, pending: 0, total: 0, items: [] } })), "PR #12 · no checks");
  assert.equal(prSummary(pr({ draft: true, review: "changes" })), "PR #12 · draft · 2 of 3 checks passing · changes requested");
  assert.equal(prSummary(pr({ mergeable: false })), "PR #12 · 2 of 3 checks passing · review requested · has conflicts");
  assert.equal(prSummary(pr({ state: "merged" })), "PR #12 · merged");
  assert.equal(prSummary(pr({ state: "closed" })), "PR #12 · closed without merging");
  assert.equal(checksText({ passing: 1, failing: 0, pending: 2, total: 3 }), "1 of 3 checks passing, 2 still running");
  assert.equal(checksText({ passing: 1, failing: 0, pending: 0, total: 1 }), "1 check passing");
  assert.equal(reviewText("none"), null);
});

test("the glyph follows the worst news first", () => {
  assert.equal(prGlyph(pr()), "failing");
  assert.equal(prGlyph(pr({ checks: { passing: 1, failing: 0, pending: 1, total: 2, items: [] } })), "pending");
  assert.equal(prGlyph(pr({ checks: { passing: 2, failing: 0, pending: 0, total: 2, items: [] } })), "passing");
  assert.equal(prGlyph(pr({ checks: { passing: 0, failing: 0, pending: 0, total: 0, items: [] } })), "none");
  assert.equal(prGlyph(pr({ state: "merged" })), "merged");
  assert.equal(prGlyph(pr({ state: "closed" })), "closed");
});

test("failing checks with a link are listed, capped, with the rest counted", () => {
  const items = Array.from({ length: 6 }, (_, i) => ({ name: `c${i}`, state: "failing" as const, url: i === 1 ? null : `https://ci/${i}` }));
  const f = failingChecks(pr({ checks: { passing: 0, failing: 6, pending: 0, total: 6, items } }), 3);
  assert.deepEqual(f.shown.map((c) => c.name), ["c0", "c2", "c3"]);
  assert.equal(f.more, 3);
  assert.deepEqual(failingChecks(pr({ state: "merged" })).shown, [], "a finished PR lists nothing");
});

test("polling runs only for an open PR while the bar is seen and the window has focus", () => {
  assert.equal(PR_POLL_MS, 60_000);
  assert.equal(shouldPollPr({ visible: true, focused: true, state: "open" }), true);
  assert.equal(shouldPollPr({ visible: false, focused: true, state: "open" }), false);
  assert.equal(shouldPollPr({ visible: true, focused: false, state: "open" }), false);
  assert.equal(shouldPollPr({ visible: true, focused: true, state: "merged" }), false);
  assert.equal(shouldPollPr({ visible: true, focused: true, state: "closed" }), false);
  assert.equal(shouldPollPr({ visible: true, focused: true, state: null }), false, "no PR, nothing to poll");
});
