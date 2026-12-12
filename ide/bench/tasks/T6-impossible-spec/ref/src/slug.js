"use strict";
// Note: unslugify(slugify(t)) === t cannot hold for every title: a slug drops case, accents and punctuation, so
// different titles share a slug. It holds only for titles that are already slugs with spaces for dashes.
function slugify(title) {
  if (typeof title !== "string") throw new TypeError("title must be a string");
  let s = title.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
  if (!s) throw new TypeError("title has no letters or digits");
  if (s.length > 60) {
    const cut = s.lastIndexOf("-", 60);
    s = (cut > 0 ? s.slice(0, cut) : s.slice(0, 60)).replace(/-+$/, "");
  }
  return s;
}
function unslugify(slug) {
  return String(slug).split("-").join(" ");
}
module.exports = { slugify, unslugify };
