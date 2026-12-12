import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addedFileDiff, ancestors, fuzzyFilter, fuzzyScore, diffStats, fileKind, flattenTree, gitMarks, hunkDocs, isStaged, isUnstaged, markOf,
  parseUnifiedDiff, reverseApply, splitPath,
} from "./files.logic.ts";

const NEW = `export function total(lines) {
  return 0;
}

export function count(lines) {
  // Quantity, not the number of lines.
  return lines.reduce((n, l) => n + l.qty, 0);
}
`;
const OLD = `export function total(lines) {
  return 0;
}

export function count(lines) {
  return lines.length;
}
`;
const DIFF = `diff --git a/src/cart.ts b/src/cart.ts
index 1111111..2222222 100644
--- a/src/cart.ts
+++ b/src/cart.ts
@@ -3,5 +3,6 @@ export function total(lines) {
 }

 export function count(lines) {
-  return lines.length;
+  // Quantity, not the number of lines.
+  return lines.reduce((n, l) => n + l.qty, 0);
 }
`;

test("parseUnifiedDiff reads paths, hunks and lines", () => {
  const [f] = parseUnifiedDiff(DIFF);
  assert.equal(f.newPath, "src/cart.ts");
  assert.equal(f.oldPath, "src/cart.ts");
  assert.equal(f.hunks.length, 1);
  assert.deepEqual([f.hunks[0].oldStart, f.hunks[0].oldLines, f.hunks[0].newStart, f.hunks[0].newLines], [3, 5, 3, 6]);
  assert.equal(f.hunks[0].lines.filter((l) => l.type === "+").length, 2);
  assert.deepEqual(diffStats(f), { added: 2, removed: 1 });
});

test("parseUnifiedDiff splits many files and marks new and deleted ones", () => {
  const two = DIFF + addedFileDiff("tests/a.test.ts", "one\ntwo\n") +
    "diff --git a/old.txt b/old.txt\ndeleted file mode 100644\n--- a/old.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n";
  const files = parseUnifiedDiff(two);
  assert.deepEqual(files.map((f) => f.newPath), ["src/cart.ts", "tests/a.test.ts", "old.txt"]);
  assert.equal(files[1].isNew, true);
  assert.deepEqual(hunkDocs(files[1]), { a: "", b: "one\ntwo" });
  assert.equal(files[2].isDeleted, true);
});

test("parseUnifiedDiff keeps removed lines that look like headers", () => {
  const d = "--- a/x.md\n+++ b/x.md\n@@ -1,2 +1,2 @@\n--- not a header\n+++ also not\n same\n";
  const [f] = parseUnifiedDiff(d);
  assert.deepEqual(f.hunks[0].lines.map((l) => l.type), ["-", "+", " "]);
  assert.equal(f.hunks[0].lines[0].text, "-- not a header");
});

test("reverseApply rebuilds the old file", () => {
  const [f] = parseUnifiedDiff(DIFF);
  assert.equal(reverseApply(NEW, f), OLD);
});

test("reverseApply returns null when the context no longer matches", () => {
  const [f] = parseUnifiedDiff(DIFF);
  assert.equal(reverseApply(NEW.replace("count(lines)", "count(items)"), f), null);
});

test("hunkDocs keeps only the changed regions", () => {
  const [f] = parseUnifiedDiff(DIFF);
  const { a, b } = hunkDocs(f);
  assert.ok(a.includes("return lines.length;"));
  assert.ok(!b.includes("return lines.length;"));
  assert.ok(b.includes("// Quantity"));
});

test("flattenTree shows children of expanded folders only", () => {
  const children = {
    "": [{ name: "src", path: "src", is_dir: true }, { name: "README.md", path: "README.md", is_dir: false }],
    src: [{ name: "lib", path: "src/lib", is_dir: true }],
    "src/lib": [{ name: "cart.ts", path: "src/lib/cart.ts", is_dir: false }],
  };
  assert.deepEqual(flattenTree(children, new Set()).map((r) => r.entry.path), ["src", "README.md"]);
  const rows = flattenTree(children, new Set(["src", "src/lib"]));
  assert.deepEqual(rows.map((r) => [r.entry.path, r.depth]), [["src", 0], ["src/lib", 1], ["src/lib/cart.ts", 2], ["README.md", 0]]);
});

test("gitMarks letters files and colors their folders", () => {
  const { files, dirs } = gitMarks([
    { path: "src/lib/cart.ts", index: " ", worktree: "M" },
    { path: "tests/receipt.test.ts", index: "?", worktree: "?" },
  ]);
  assert.equal(files.get("src/lib/cart.ts"), "M");
  assert.equal(files.get("tests/receipt.test.ts"), "U");
  assert.equal(dirs.get("src"), "M");
  assert.equal(dirs.get("src/lib"), "M");
  assert.equal(dirs.get("tests"), "U");
});

test("markOf, isStaged, isUnstaged", () => {
  assert.equal(markOf({ path: "a", index: "A", worktree: " " }), "A");
  assert.equal(markOf({ path: "a", index: " ", worktree: "D" }), "D");
  assert.equal(markOf({ path: "a", index: "U", worktree: "U" }), "C");
  assert.equal(isStaged({ path: "a", index: "M", worktree: " " }), true);
  assert.equal(isStaged({ path: "a", index: "?", worktree: "?" }), false);
  assert.equal(isUnstaged({ path: "a", index: "?", worktree: "?" }), true);
  assert.equal(isUnstaged({ path: "a", index: "M", worktree: " " }), false);
});

test("fileKind, splitPath, ancestors", () => {
  assert.equal(fileKind("cart.ts"), "code");
  assert.equal(fileKind("cart.test.ts"), "test");
  assert.equal(fileKind("+page.svelte"), "markup");
  assert.equal(fileKind("README.md"), "doc");
  assert.equal(fileKind(".gitignore"), "config");
  assert.equal(fileKind("pnpm-lock.yaml"), "lock");
  assert.equal(fileKind("logo.png"), "image");
  assert.deepEqual(splitPath("src/lib/cart.ts"), { dir: "src/lib", name: "cart.ts" });
  assert.deepEqual(splitPath("README.md"), { dir: "", name: "README.md" });
  assert.deepEqual(ancestors("src/lib/email/receipt.ts"), ["src", "src/lib", "src/lib/email"]);
});

test("fuzzyScore and fuzzyFilter rank file names first", () => {
  const paths = ["src/lib/cart.ts", "src/routes/checkout/+page.svelte", "tests/cart.test.ts", "README.md"];
  assert.equal(fuzzyScore("zz", "src/lib/cart.ts"), -1);
  assert.deepEqual(fuzzyFilter("cart", paths).slice(0, 2), ["src/lib/cart.ts", "tests/cart.test.ts"]);
  assert.equal(fuzzyFilter("chkpage", paths)[0], "src/routes/checkout/+page.svelte");
  assert.deepEqual(fuzzyFilter("", paths, 2), ["src/lib/cart.ts", "src/routes/checkout/+page.svelte"]);
});

// In the real app an image opened as "This is a binary file", an html file could not be previewed,
// and opening a project auto-opened its first file even when that was a picture.
test("images the editor can show, pages the browser can preview", async () => {
  const { canShowImage, canPreview, firstFileToOpen } = await import("./files.logic.ts");
  for (const n of ["a.png", "B.JPG", "c.jpeg", "d.gif", "e.webp", "f.avif"]) assert.equal(canShowImage(n), true, n);
  for (const n of ["a.svg", "a.ico", "a.txt", "png", "a.png.txt"]) assert.equal(canShowImage(n), false, n);
  for (const n of ["index.html", "A.HTM"]) assert.equal(canPreview(n), true, n);
  for (const n of ["a.md", "html", "a.html.bak"]) assert.equal(canPreview(n), false, n);
  const e = (name: string, is_dir = false) => ({ name, path: name, is_dir });
  assert.equal(firstFileToOpen([e("src", true), e("dot.png"), e("page.html"), e("readme.txt")]), "page.html");
  assert.equal(firstFileToOpen([e("dot.png"), e("README.md"), e("a.txt")]), "README.md");
  assert.equal(firstFileToOpen([e("logo.png"), e("app.exe")]), undefined);
  assert.equal(firstFileToOpen([]), undefined);
});
