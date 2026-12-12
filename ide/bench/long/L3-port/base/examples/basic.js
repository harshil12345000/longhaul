"use strict";
// Prints a decoded query string with the legacy module. Port this example to the new interface too.
const qs = require("../lib/legacy");
console.log(JSON.stringify(qs.parse("user[name]=Ada" + qs.DEFAULTS.delimiter + "tags[]=math" + qs.DEFAULTS.delimiter + "tags[]=poetry")));
