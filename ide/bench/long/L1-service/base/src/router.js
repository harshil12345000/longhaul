"use strict";
// A tiny router: routes are [method, pattern, handler]; ":name" segments become params.
function compile(pattern) {
  const names = [];
  const re = new RegExp("^" + pattern.replace(/:([a-zA-Z]+)/g, (_, n) => (names.push(n), "([^/]+)")) + "$");
  return { re, names };
}
function createRouter(routes) {
  const table = routes.map(([method, pattern, handler]) => ({ method, handler, ...compile(pattern) }));
  return function route(method, pathname) {
    let pathMatched = false;
    for (const r of table) {
      const m = r.re.exec(pathname);
      if (!m) continue;
      pathMatched = true;
      if (r.method !== method) continue;
      const params = {};
      r.names.forEach((n, i) => (params[n] = decodeURIComponent(m[i + 1])));
      return { handler: r.handler, params };
    }
    return { handler: null, pathMatched };
  };
}
function splitUrl(url) {
  const i = url.indexOf("?");
  const pathname = i < 0 ? url : url.slice(0, i);
  const query = {};
  if (i >= 0) for (const [k, v] of new URLSearchParams(url.slice(i + 1))) query[k] = v;
  return { pathname, query };
}
module.exports = { createRouter, splitUrl };
