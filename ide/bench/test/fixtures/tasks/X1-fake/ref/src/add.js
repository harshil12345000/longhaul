"use strict";
const add = (a, b) => a + b;
const sum = (list) => list.reduce(add, 0);
module.exports = { add, sum };
