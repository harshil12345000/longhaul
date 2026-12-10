// Number of pages needed for `total` items with `size` items per page.
export function pages(total, size) {
  return Math.floor(total / size);
}
