import { test } from "node:test";
import assert from "node:assert/strict";
import {
  type ViewItem, type ViewOpts, DEFAULT_SHOW, addSection, buildView, changedShow, chatStatus, dateBucket, defaultView, deleteSection, dirWords,
  filterItems, isDefaultView, limitGroups, moveSection, naturalDir, parseView, parseViews, pruneMembers, renameSection, resetView,
  sectionNameError, setSection, sortItems,
} from "./chatView.logic.ts";
import { emptyLayout, parseLayout } from "./layout.logic.ts";

// A fixed clock: Saturday 12 December 2026, 15:00 local time.
const NOW = new Date(2026, 11, 12, 15, 0, 0).getTime();
const H = 3600e3;
const D = 24 * H;

function item(id: string, over: Partial<ViewItem<null>> = {}): ViewItem<null> {
  return { id, name: id, updated: NOW - H, created: NOW - 2 * H, pinned: false, unread: false, archived: false, status: "idle", agents: false, keep: false, ref: null, ...over };
}
const ids = (l: { id: string }[]) => l.map((t) => t.id);
const opts = (o: Partial<ViewOpts> = {}): ViewOpts => ({ group: "none", sort: "recent", dir: "desc", show: { ...DEFAULT_SHOW }, sections: [], members: {}, collapsed: [], ...o });

test("date buckets follow the local calendar day of the fixed clock", () => {
  const midnight = new Date(2026, 11, 12, 0, 0, 0).getTime();
  assert.equal(dateBucket(NOW - H, NOW), "today");
  assert.equal(dateBucket(midnight, NOW), "today");
  assert.equal(dateBucket(midnight - 1, NOW), "yesterday");
  assert.equal(dateBucket(midnight - D, NOW), "yesterday");
  assert.equal(dateBucket(midnight - D - 1, NOW), "week");
  assert.equal(dateBucket(midnight - 7 * D, NOW), "week");
  assert.equal(dateBucket(midnight - 7 * D - 1, NOW), "month");
  assert.equal(dateBucket(midnight - 30 * D, NOW), "month");
  assert.equal(dateBucket(midnight - 30 * D - 1, NOW), "older");
  assert.equal(dateBucket(0, NOW), "older");
});

test("group by date: buckets in order by last activity, empty ones left out", () => {
  const list = [item("a", { updated: NOW - H }), item("b", { updated: NOW - 20 * H }), item("c", { updated: NOW - 3 * D }), item("d", { updated: NOW - 90 * D }), item("e", { updated: NOW - 2 * H })];
  const v = buildView(list, opts({ group: "date" }), NOW);
  assert.deepEqual(v.groups.map((g) => g.key), ["date:today", "date:yesterday", "date:week", "date:older"]);
  assert.deepEqual(v.groups.map((g) => g.label), ["Today", "Yesterday", "Previous 7 days", "Older"]);
  assert.deepEqual(ids(v.groups[0].items), ["a", "e"], "newest first inside a bucket");
});

test("group by status: what needs you first; status from jobs and marks", () => {
  assert.equal(chatStatus({ archived: true, needsYou: true, working: true, unread: true, done: true }), "archived");
  assert.equal(chatStatus({ archived: false, needsYou: true, working: true, unread: true, done: false }), "needs");
  assert.equal(chatStatus({ archived: false, needsYou: false, working: true, unread: true, done: false }), "working");
  assert.equal(chatStatus({ archived: false, needsYou: false, working: false, unread: true, done: true }), "unread");
  assert.equal(chatStatus({ archived: false, needsYou: false, working: false, unread: false, done: true }), "done");
  assert.equal(chatStatus({ archived: false, needsYou: false, working: false, unread: false, done: false }), "idle");
  const list = [item("i"), item("w", { status: "working" }), item("n", { status: "needs" }), item("d", { status: "done" }), item("u", { status: "unread", unread: true }), item("x", { status: "archived", archived: true })];
  const hiddenArchived = buildView(list, opts({ group: "status" }), NOW);
  assert.deepEqual(hiddenArchived.groups.map((g) => g.key), ["status:needs", "status:working", "status:unread", "status:done", "status:idle"]);
  const withArchived = buildView(list, opts({ group: "status", show: { ...DEFAULT_SHOW, archived: true } }), NOW);
  assert.deepEqual(withArchived.groups.map((g) => g.label), ["Needs you", "Working", "Unread", "Done and checked", "Other chats", "Archived"]);
});

test("every sort key and direction, ties broken the same way both ways", () => {
  const list = [
    item("b", { name: "Beta", updated: 5, created: 1 }),
    item("a", { name: "alpha", updated: 5, created: 3 }),
    item("c", { name: "Chat 10", updated: 9, created: 3 }),
    item("d", { name: "Chat 9", updated: 1, created: 2 }),
  ];
  assert.deepEqual(ids(sortItems(list, "recent", "desc")), ["c", "a", "b", "d"], "a and b tie on time: name breaks it");
  assert.deepEqual(ids(sortItems(list, "recent", "asc")), ["d", "a", "b", "c"], "the tie keeps A to Z when flipped");
  assert.deepEqual(ids(sortItems(list, "created", "desc")), ["a", "c", "d", "b"]);
  assert.deepEqual(ids(sortItems(list, "created", "asc")), ["b", "d", "a", "c"]);
  assert.deepEqual(ids(sortItems(list, "name", "asc")), ["a", "b", "d", "c"], "case does not matter; numbers sort as numbers");
  assert.deepEqual(ids(sortItems(list, "name", "desc")), ["c", "d", "b", "a"]);
  const twins = [item("y", { name: "Same", updated: 1 }), item("x", { name: "Same", updated: 1 })];
  assert.deepEqual(ids(sortItems(twins, "name", "asc")), ["x", "y"], "full ties fall back to the id");
  assert.deepEqual(ids(sortItems(twins, "name", "desc")), ["x", "y"]);
});

test("manual order: the saved order, new chats first and newest first, direction ignored", () => {
  const list = [item("a", { updated: 1 }), item("b", { updated: 2 }), item("c", { updated: 3 }), item("n1", { updated: 9 }), item("n2", { updated: 8 })];
  assert.deepEqual(ids(sortItems(list, "manual", "desc", ["b", "gone", "a", "c"])), ["n1", "n2", "b", "a", "c"]);
  assert.deepEqual(ids(sortItems(list, "manual", "asc", ["b", "a", "c"])), ["n1", "n2", "b", "a", "c"]);
  assert.deepEqual(ids(sortItems(list, "manual", "desc", undefined)), ["n1", "n2", "c", "b", "a"]);
});

test("natural directions and their words", () => {
  assert.equal(naturalDir("name"), "asc");
  assert.equal(naturalDir("recent"), "desc");
  assert.equal(naturalDir("created"), "desc");
  assert.equal(dirWords("name", "asc"), "A to Z");
  assert.equal(dirWords("recent", "asc"), "Oldest first");
  assert.equal(dirWords("created", "desc"), "Newest first");
});

test("show filters and the hidden count", () => {
  const list = [
    item("u", { unread: true, status: "unread" }), item("w", { status: "working", agents: true }), item("n", { status: "needs" }),
    item("i"), item("x", { archived: true, status: "archived", unread: true }),
  ];
  assert.deepEqual(filterItems(list, DEFAULT_SHOW), { shown: list.slice(0, 4), hidden: 0 }, "archived chats are not counted as hidden by default");
  const unread = filterItems(list, { ...DEFAULT_SHOW, unread: true });
  assert.deepEqual(ids(unread.shown), ["u"]);
  assert.equal(unread.hidden, 3);
  const running = filterItems(list, { ...DEFAULT_SHOW, running: true });
  assert.deepEqual(ids(running.shown), ["w", "n"], "running means working or waiting on you");
  assert.equal(running.hidden, 2);
  assert.deepEqual(ids(filterItems(list, { ...DEFAULT_SHOW, agents: true }).shown), ["w"]);
  const both = filterItems(list, { ...DEFAULT_SHOW, archived: true, unread: true });
  assert.deepEqual(ids(both.shown), ["u", "x"]);
  assert.equal(both.hidden, 3);
  assert.equal(changedShow(DEFAULT_SHOW), 0);
  assert.equal(changedShow({ ...DEFAULT_SHOW, time: false, unread: true }), 2);
});

test("pinned on top unless turned off; sections above the rest in every grouping", () => {
  const list = [item("p", { pinned: true, updated: NOW - 10 * D }), item("s1", { updated: NOW - 3 * D }), item("r", { updated: NOW - H }), item("s2", { updated: NOW - 2 * H })];
  const sections = [{ id: "A", name: "Streaks" }, { id: "B", name: "Empty" }];
  const members = { s1: "A", s2: "A" };
  const none = buildView(list, opts({ sections, members }), NOW);
  assert.deepEqual(none.groups.map((g) => [g.key, g.label, ids(g.items).join()]), [["pinned", "Pinned", "p"], ["sec:A", "Streaks", "s2,s1"], ["sec:B", "Empty", ""], ["list", "Chats", "r"]]);
  const date = buildView(list, opts({ group: "date", sections, members }), NOW);
  assert.deepEqual(date.groups.map((g) => g.key), ["pinned", "sec:A", "sec:B", "date:today"]);
  const bySection = buildView(list, opts({ group: "section", sections, members }), NOW);
  assert.equal(bySection.groups.at(-1)?.label, "Not in a section");
  const unpinned = buildView(list, opts({ show: { ...DEFAULT_SHOW, pinned: false } }), NOW);
  assert.deepEqual(unpinned.groups.map((g) => [g.key, g.label, ids(g.items).join()]), [["list", "", "r,s2,s1,p"]], "no header when nothing sits above the list");
  const shut = buildView(list, opts({ sections, members, collapsed: ["sec:A"] }), NOW);
  assert.equal(shut.groups.find((g) => g.key === "sec:A")?.collapsed, true);
});

test("show N more keeps open chats and section headers, folded groups do not count", () => {
  const list = Array.from({ length: 12 }, (_, i) => item(`c${i}`, { updated: NOW - i * H, keep: i === 11 }));
  const v = buildView(list, opts({ sections: [{ id: "A", name: "Empty" }] }), NOW);
  const cut = limitGroups(v.groups, 5, (t) => t.keep);
  assert.equal(cut.more, 6);
  assert.deepEqual(cut.groups.map((g) => g.key), ["sec:A", "list"]);
  assert.deepEqual(ids(cut.groups[1].items), ["c0", "c1", "c2", "c3", "c4", "c11"]);
  assert.equal(cut.groups[1].count, 12, "the header still counts every chat");
  const folded = limitGroups(buildView(list, opts({ collapsed: ["list"] }), NOW).groups, 5, () => false);
  assert.equal(folded.more, 0);
});

test("sections: create, rename, move, put chats in, delete sends them back", () => {
  let v = defaultView();
  assert.equal(sectionNameError("  ", v.sections), "Give the section a name.");
  assert.equal(sectionNameError("x".repeat(31), v.sections), "Use 30 characters or fewer.");
  v = addSection(v, "A", "  Streaks   work ");
  assert.deepEqual(v.sections, [{ id: "A", name: "Streaks work" }]);
  assert.equal(sectionNameError("streaks WORK", v.sections), "There is already a section called “streaks WORK”.");
  assert.equal(sectionNameError("Streaks work", v.sections, "A"), null, "renaming to its own name is fine");
  assert.equal(addSection(v, "B", "streaks work"), v, "a duplicate name changes nothing");
  v = addSection(v, "B", "Docs");
  v = renameSection(v, "B", "Docs and notes");
  v = moveSection(v, "B", -1);
  assert.deepEqual(v.sections.map((s) => s.id), ["B", "A"]);
  assert.equal(moveSection(v, "B", -1), v, "first stays first");
  v = setSection(v, "s1", "A");
  v = setSection(v, "s2", "A");
  v = setSection(v, "s1", "B");
  assert.deepEqual(v.members, { s1: "B", s2: "A" }, "a chat sits in one section");
  assert.deepEqual(setSection(v, "s3", "nope").members, v.members, "an unknown section is ignored");
  v = { ...v, collapsed: ["sec:A", "list"] };
  v = deleteSection(v, "A");
  assert.deepEqual(v.sections.map((s) => s.id), ["B"]);
  assert.deepEqual(v.members, { s1: "B" });
  assert.deepEqual(v.collapsed, ["list"]);
  v = setSection(v, "s1", null);
  assert.deepEqual(v.members, {});
  let many = defaultView();
  for (let i = 0; i < 20; i++) many = addSection(many, `x${i}`, `S ${i}`);
  assert.equal(sectionNameError("One more", many.sections), "A project can have up to 20 sections.");
});

test("stale chats drop out of their section", () => {
  const v = setSection(setSection(addSection(defaultView(), "A", "Streaks"), "keep", "A"), "gone", "A");
  assert.deepEqual(pruneMembers(v, new Set(["keep"])).members, { keep: "A" });
  assert.equal(pruneMembers(v, new Set(["keep", "gone"])), v, "nothing to drop: same object");
});

test("reset: view options back to default, sections stay", () => {
  let v = addSection(defaultView(), "A", "Streaks");
  v = setSection(v, "s1", "A");
  assert.equal(isDefaultView(v, undefined), true, "sections alone are not a change");
  assert.equal(isDefaultView(v, "name"), false);
  const changed = { ...v, group: "date" as const, dir: "asc" as const, show: { ...v.show, time: false }, collapsed: ["list"] };
  assert.equal(isDefaultView(changed, "recent"), false);
  const back = resetView(changed);
  assert.equal(isDefaultView(back, undefined), true);
  assert.deepEqual(back.sections, v.sections);
  assert.deepEqual(back.members, { s1: "A" });
});

test("saved views: unknown values ignored, stale section ids dropped", () => {
  const v = parseView({
    group: "planet", dir: "sideways", show: { time: false, unread: "yes", future: true }, collapsed: ["list", 3, "list"],
    sections: [{ id: "A", name: " Streaks " }, { id: "A", name: "Twice" }, { id: "B", name: "" }, { id: "C", name: "x".repeat(31) }, "junk", { id: "D", name: "Docs" }],
    members: { s1: "A", s2: "gone", s3: 4, s4: "D" },
  });
  assert.equal(v.group, "none");
  assert.equal(v.dir, "desc");
  assert.deepEqual(v.show, { ...DEFAULT_SHOW, time: false });
  assert.deepEqual(v.collapsed, ["list"]);
  assert.deepEqual(v.sections, [{ id: "A", name: "Streaks" }, { id: "D", name: "Docs" }]);
  assert.deepEqual(v.members, { s1: "A", s4: "D" });
  assert.deepEqual(parseView(null), defaultView());
  assert.deepEqual(parseViews([1, 2]), {});
  assert.deepEqual(parseViews({ p1: { group: "date" } }).p1.group, "date");
});

test("migration: a version 1 layout reads as version 2 with its sort kept and default views", () => {
  const v1 = JSON.stringify({ v: 1, projects: ["p1"], chats: { p1: ["s2", "s1"] }, sort: { p1: "manual", p2: "name" }, panelTabs: ["job"], panelHidden: [], rail: ["chat"], railHidden: [] });
  const l = parseLayout(v1);
  assert.equal(l.v, 2);
  assert.deepEqual(l.sort, { p1: "manual", p2: "name" });
  assert.deepEqual(l.chats, { p1: ["s2", "s1"] });
  assert.deepEqual(l.views, {});
  const v2 = parseLayout(JSON.stringify({ ...JSON.parse(v1), v: 2, sort: { p1: "created" }, views: { p1: { group: "status", sections: [{ id: "A", name: "Streaks" }], members: { s1: "A" } } } }));
  assert.equal(v2.sort.p1, "created");
  assert.equal(v2.views.p1.group, "status");
  assert.deepEqual(v2.views.p1.members, { s1: "A" });
  const future = parseLayout(JSON.stringify({ v: 9, views: { p1: { group: "date", newThing: 1 } } }));
  assert.equal(future.views.p1.group, "date", "a newer file still gives what this version knows");
  assert.deepEqual(emptyLayout().views, {});
});
