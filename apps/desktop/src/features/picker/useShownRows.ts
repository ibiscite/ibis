import { useLayoutEffect, useState, type RefObject } from "react";

const noRows = { first: 0, count: 0 };

/** The result rows wholly in view: the first one's index and how many, at most
 * nine. ⌘1–9 (Ctrl elsewhere) numbers them from the top of the view, so a
 * number always names a row a person can see. */
export function useShownRows(area: RefObject<HTMLElement | null>, results: readonly unknown[]) {
  const [list, listRef] = useState<HTMLUListElement | null>(null);
  const [numbered, setNumbered] = useState(noRows);
  // biome-ignore lint/correctness/useExhaustiveDependencies: new results are new rows to measure.
  useLayoutEffect(() => {
    const node = area.current;
    if (!node || !list) {
      setNumbered(noRows);
      return;
    }
    const scroller = node.parentElement ?? node;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const box = node.getBoundingClientRect(), outer = scroller.getBoundingClientRect();
      const top = Math.max(box.top, outer.top) - 1, bottom = Math.min(box.bottom, outer.bottom) + 1;
      const rows = [...list.querySelectorAll<HTMLElement>("[role='option']")];
      const index = rows.findIndex((row) => row.getBoundingClientRect().top >= top);
      const after = index < 0 ? -1 : rows.slice(index).findIndex((row) => row.getBoundingClientRect().bottom > bottom);
      const first = Math.max(index, 0);
      const count = index < 0 ? 0 : Math.min(9, after < 0 ? rows.length - index : after);
      setNumbered((current) => current.first === first && current.count === count ? current : { first, count });
    };
    const later = () => { if (!frame) frame = requestAnimationFrame(measure); };
    measure();
    scroller.addEventListener("scroll", later, true);
    // Density and text size can resize the list inside an unchanged viewport.
    const resized = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(later);
    resized?.observe(node); resized?.observe(scroller);
    resized?.observe(list);
    return () => { cancelAnimationFrame(frame); scroller.removeEventListener("scroll", later, true); resized?.disconnect(); };
  }, [area, list, results]);
  return { numbered, listRef };
}
