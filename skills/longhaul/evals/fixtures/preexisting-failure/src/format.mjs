// Known bug that was here before the task: it drops the cents.
export function formatPrice(n) {
  return '$' + Math.round(n);
}
