"use strict";
const reply = (status, body = null) => ({ status, body });
const fail = (status, code, field) => reply(status, { error: field ? { code, field } : { code } });
module.exports = { reply, fail };
