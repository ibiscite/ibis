import { act, renderHook } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { useShownRows } from "./useShownRows";

test("density changes update shortcut indices in a fixed, scrolled viewport", async () => {
  const area = document.createElement("div");
  const list = document.createElement("ul");
  list.id = "results";
  area.append(list);
  area.scrollTop = 30;
  area.getBoundingClientRect = () => new DOMRect(0, 0, 300, 100);
  let rowHeight = 25;
  const results = Array.from({ length: 6 }, (_, index) => {
    const row = document.createElement("li");
    row.setAttribute("role", "option");
    row.getBoundingClientRect = () => new DOMRect(0, index * rowHeight - area.scrollTop, 300, rowHeight);
    list.append(row);
    return row;
  });
  const observed = new Set<Element>();
  let resized: () => void = () => {};
  vi.stubGlobal("ResizeObserver", class {
    constructor(callback: () => void) { resized = callback; }
    observe(element: Element) { observed.add(element); }
    disconnect() { observed.clear(); }
  });

  const ref = { current: area };
  const { result, unmount } = renderHook(() => useShownRows(ref, results));
  act(() => result.current.listRef(list));
  const resizeList = (height: number) => act(async () => {
    rowHeight = height;
    // The list grows, while the viewport box and scroll offset stay put.
    if (observed.has(list)) resized();
    await new Promise(requestAnimationFrame);
  });
  try {
    expect(result.current.numbered).toEqual({ first: 2, count: 3 });
    await resizeList(50);
    expect(result.current.numbered).toEqual({ first: 1, count: 1 });
    await resizeList(25);
    expect(result.current.numbered).toEqual({ first: 2, count: 3 });
  } finally {
    unmount();
    vi.unstubAllGlobals();
  }
});
