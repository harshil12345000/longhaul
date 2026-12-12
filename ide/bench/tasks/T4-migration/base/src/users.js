"use strict";
function findByEmail(store, email) {
  return store.users.find((u) => u.email === email);
}
function addUser(store, { name, email }) {
  const id = store.users.length + 1;
  const user = { id, name, email };
  store.users.push(user);
  return user;
}
module.exports = { findByEmail, addUser };
