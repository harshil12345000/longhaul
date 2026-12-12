// Calls `fn` each time the element scrolls into view (the next page of a long chat list is drawn when its
// "Show N more" line comes near). No polling: one IntersectionObserver per element.
export function visible(node: HTMLElement, fn: () => void) {
  let cb = fn;
  const io = new IntersectionObserver((entries) => { if (entries.some((e) => e.isIntersecting)) cb(); }, { rootMargin: "300px 0px" });
  io.observe(node);
  return {
    update(next: () => void) {
      cb = next;
    },
    destroy() {
      io.disconnect();
    },
  };
}
