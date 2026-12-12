"use strict";
const { QueryCodec } = require("../src");
const c = new QueryCodec();
const D = QueryCodec.defaults.delimiter;
console.log(JSON.stringify(c.decode("user[name]=Ada" + D + "tags[]=math" + D + "tags[]=poetry")));
