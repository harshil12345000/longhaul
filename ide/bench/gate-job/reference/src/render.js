"use strict";
const { formatMoney } = require("./money.js");
const renderInvoice = (i) => [`Subtotal  ${formatMoney(i.subtotal)}`, `Discount  -${formatMoney(i.discount)}`, `Tax  ${formatMoney(i.tax)}`, `Total  ${formatMoney(i.total)}`].join("\n");
module.exports = { renderInvoice };
