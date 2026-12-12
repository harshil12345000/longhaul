"use strict";
const lc = (s) => String(s).toLowerCase();
function findByEmail(store, email) {
  return store.users.find((u) => lc(u.email) === lc(email));
}
function addUser(store, { firstName, lastName = "", email, tags = [] }) {
  const id = store.users.reduce((m, u) => Math.max(m, u.id), 0) + 1;
  const user = { id, firstName, lastName, email: lc(email), tags: [...tags] };
  store.users.push(user);
  return user;
}
function fullName(u) {
  return u.lastName ? `${u.firstName} ${u.lastName}` : u.firstName;
}
function addTag(store, id, tag) {
  const u = store.users.find((x) => x.id === id);
  if (!u) throw new Error(`unknown user ${id}`);
  const t = lc(tag);
  if (!u.tags.includes(t)) u.tags.push(t);
  return u;
}
function findByTag(store, tag) {
  const t = lc(tag);
  return store.users
    .filter((u) => u.tags.includes(t))
    .sort((a, b) => (a.lastName < b.lastName ? -1 : a.lastName > b.lastName ? 1 : a.firstName < b.firstName ? -1 : a.firstName > b.firstName ? 1 : 0));
}
module.exports = { findByEmail, addUser, fullName, addTag, findByTag };
