"use strict";
const { calcTotal, subtotal } = require("./src/cart.js");
const { applyDiscount } = require("./src/discount.js");
const { formatMoney } = require("./src/money.js");
const { renderReceipt } = require("./src/receipt.js");
module.exports = { calcTotal, subtotal, applyDiscount, formatMoney, renderReceipt };
