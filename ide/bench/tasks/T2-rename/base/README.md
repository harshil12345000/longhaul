# tiny-shop

A tiny cart library (CommonJS, no dependencies). `npm test` runs `node --test`.

## Change request

1. Rename the public functions everywhere (source, `index.js` and the tests):
   - `calcTotal` becomes `cartTotal`
   - `applyDiscount` becomes `applyCoupon`
   The old names must no longer exist or be exported. Behaviour stays exactly the same, apart from the two bug fixes
   below. `subtotal`, `formatMoney` and `renderReceipt` keep their names and output format.
2. Move `src/discount.js` to `src/coupons.js` (the old file must be gone).
3. Fix two bugs users reported:
   - Money with fewer than 10 cents prints wrong: 1005 cents shows as `$10.5` instead of `$10.05`, and 1000 shows as
     `$10.0` instead of `$10.00`.
   - A fixed-amount coupon larger than the total gives a negative total. A total must never go below zero
     (also on the receipt).
