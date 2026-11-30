import { afterEach, expect, test, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { emit } from "@tauri-apps/api/event";
import { App } from "./App";
import type { Density } from "./api";
import { backend, chooseFromMore, resetApp, result } from "./testing/app";

afterEach(resetApp);
const library = { revision: "1", state: "loaded", has_snapshot: true, zotero: false, snapshot_zotero: false,
  name: "thesis.bib", snapshot_name: "thesis.bib", references: 12, warnings: 0, error: null, problem: null,
  stale: false, zotero_libraries: [], source_counts: { "synthetic-file": 12 }, checked_at: null, updated_at: null };
const search = () => screen.getByLabelText("Search references");
const press = (key: string, modifiers = {}) => fireEvent.keyDown(document.activeElement!, { key, ...modifiers });
const commandO = () => press("o", { ctrlKey: true });
const chooseSources = () => chooseFromMore("Choose Library…");
const fileRow = () => screen.getByRole("option", { name: /^Choose a Library File…/ });

test("an accepted file drop leaves Choose Library and shows the dropped library's results", async () => {
  const dropped = { ...library, revision: "2", name: "dropped.bib", snapshot_name: "dropped.bib" };
  let current = library;
  const open = vi.fn(() => null);
  backend({ library_status: () => current,
    open_library_source: open,
    search: () => ({ revision: current.revision, results: [{ ...result("dropped", "Invented dropped reference"), revision: current.revision }] }) });
  render(<App />);
  await screen.findByText("Invented dropped reference");
  act(() => search().focus());
  await chooseSources();
  await screen.findByRole("option", { name: /^Use Zotero/ });
  act(() => fileRow().focus());
  await act(async () => { await emit("library:file-dropped"); });
  current = dropped;
  await act(async () => { await emit("library:changed", dropped); });
  expect(await screen.findByText("Invented dropped reference")).toBeTruthy();
  expect(screen.queryByRole("option", { name: /^Use Zotero/ })).toBeNull();
  expect(screen.getByRole("status", { name: "Library status" }).textContent).toContain("dropped.bib");
  expect(document.activeElement).toBe(search());
  commandO();
  await waitFor(() => expect(open).toHaveBeenCalledOnce());
});

test("changing density after dismissing Choose Library updates shortcuts in the remounted list", async () => {
  let density: Density = "compact";
  const results = Array.from({ length: 4 }, (_, index) => result(`row-${index}`, `Invented reference ${index + 1}`));
  backend({
    library_status: () => library,
    search: () => results,
    picker_preferences: () => ({ output: "pandoc", density }),
  });

  const viewport = new DOMRect(0, 0, 300, 100);
  const getRect = HTMLElement.prototype.getBoundingClientRect;
  const geometry = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.matches(".results-area, .picker-content")) return viewport;
    if (this.matches("#results [role='option']")) {
      const height = this.dataset.density === "compact" ? 25 : 50;
      const index = Number(this.id.slice("result-".length));
      return new DOMRect(0, index * height, 300, height);
    }
    return getRect.call(this);
  });

  const observers = new Map<() => void, Set<Element>>();
  vi.stubGlobal("ResizeObserver", class {
    constructor(private readonly notify: () => void) {}
    observe(target: Element) {
      const targets = observers.get(this.notify) ?? new Set();
      targets.add(target);
      observers.set(this.notify, targets);
    }
    disconnect() { observers.delete(this.notify); }
  });
  const observing = (list: Element) => [...observers].filter(([, targets]) => targets.has(list));
  const shortcuts = (list: HTMLElement) => within(list).getAllByRole("option").map((row) => row.getAttribute("aria-keyshortcuts"));
  const { unmount } = render(<App />);
  try {
    const original = await screen.findByRole("listbox", { name: "Results" });
    const originalShortcuts = shortcuts(original);
    expect(originalShortcuts.filter(Boolean)).toHaveLength(4);
    await chooseSources();
    await screen.findByRole("option", { name: /^Use Zotero/ });
    expect(original.isConnected).toBe(false);
    act(() => fileRow().focus());
    press("Escape");

    const remounted = await screen.findByRole("listbox", { name: "Results" });
    expect(remounted).not.toBe(original);
    expect(shortcuts(remounted)).toEqual(originalShortcuts);
    density = "comfortable";
    await act(async () => { await emit("preferences:changed", {}); });
    await waitFor(() => expect(within(remounted).getAllByRole("option")[0]?.dataset.density).toBe("comfortable"));
    await act(async () => {
      // Only the list grows. Its enclosing viewport and scroll position stay fixed.
      for (const [notify] of observing(remounted)) notify();
      await new Promise(requestAnimationFrame);
    });
    expect(shortcuts(remounted)).toEqual([...originalShortcuts.slice(0, 2), null, null]);
    expect(observing(original)).toHaveLength(0);
    expect(observing(remounted)).toHaveLength(1);
    unmount();
    expect(observing(remounted)).toHaveLength(0);
  } finally {
    unmount();
    geometry.mockRestore();
    vi.unstubAllGlobals();
  }
});
