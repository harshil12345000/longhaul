"use strict";
const fs = require("node:fs");
function splitName(name) {
  const s = String(name || "");
  const i = s.indexOf(" ");
  return i < 0 ? [s, ""] : [s.slice(0, i), s.slice(i + 1)];
}
function migrate(data) {
  if (!data || typeof data !== "object") throw new Error("unsupported version: not an object");
  if (data.version === 2) return JSON.parse(JSON.stringify(data));
  if (data.version !== 1) throw new Error(`unsupported version: ${data.version}`);
  return {
    version: 2,
    users: data.users.map((u) => {
      const [firstName, lastName] = splitName(u.name);
      return { id: u.id, firstName, lastName, email: String(u.email).toLowerCase(), tags: [] };
    }),
  };
}
function migrateFile(file) {
  const data = JSON.parse(fs.readFileSync(file, "utf8"));
  if (data.version === 2) return "already v2";
  const v2 = migrate(data);
  fs.writeFileSync(file, JSON.stringify(v2, null, 2) + "\n");
  return `migrated ${v2.users.length} users`;
}
if (require.main === module) {
  const file = process.argv[2];
  if (!file) {
    console.error("usage: node src/migrate.js <file>");
    process.exit(2);
  }
  console.log(migrateFile(file));
}
module.exports = { migrate, migrateFile };
