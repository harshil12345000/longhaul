"use strict";
const { DEFAULTS, resolveOptions } = require("./options.js");
const { decodeQuery, encodeQuery } = require("./core.js");
class QueryCodec {
  constructor(options) {
    this.options = resolveOptions(options);
  }
  decode(str) {
    return decodeQuery(str, this.options);
  }
  encode(obj) {
    return encodeQuery(obj, this.options);
  }
}
QueryCodec.defaults = DEFAULTS;
module.exports = { QueryCodec };
