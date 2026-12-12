class CacheError extends Error { constructor(code, message) { super(message); this.name = "CacheError"; this.code = code; } }
module.exports = { CacheError };
