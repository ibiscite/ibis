// Real built picker + invented IPC. Browser layout evidence, not native input/engine proof.
// Serve `pnpm build` with `pnpm exec vite preview`; reuse an installed Playwright.
// Use --frame to check the standard frame and startup notices without the extended scenarios.
import assert from "node:assert/strict";
import { citationPreview } from "../../test-fixtures.ts";
import { dismissMenu, hasMiddleViewport, isSeatedInspector, isWholeNotice, isWholeShelf, noticeText, shelfControl, waitForLayout } from "./picker-layout-checks.mjs";
const { chromium } = await import(process.env.IBIS_PLAYWRIGHT_MODULE || "playwright-core");
const args = process.argv.slice(2);
const frameOnly = args.includes("--frame");
const base = new URL(args.find((arg) => arg !== "--frame") ?? "http://127.0.0.1:4173");
assert.ok(["127.0.0.1", "localhost"].includes(base.hostname), "Use a loopback fixture server");
const browser = await chromium.launch({ headless: true });
let profiles = 0;
try {
  const cases = [720, 480].flatMap((width) => [false, true].flatMap((larger) => ["light", "dark"].map((colorScheme) => ({ width, larger, colorScheme, scale: 1 }))));
  cases.push(...[720, 480].flatMap((width) => [false, true].map((larger) => ({ width, larger, colorScheme: "light", scale: 1, startupNotice: true }))));
  if (!frameOnly) {
    cases.push(...[false, true].map((larger) => ({ width: 720, larger, colorScheme: "light", scale: 1, largeNotice: true })));
    cases.push(...[false, true].flatMap((larger) => ["progress", "settings"].map((pointerNotice) => ({ width: 720, larger, colorScheme: "light", scale: 1, pointerNotice }))));
    cases.push(...[720, 480].flatMap((width) => [false, true].flatMap((larger) =>
      ["first-run", "empty-library", "loading", "recovery"].map((viewState) => ({ width, larger, colorScheme: "light", scale: 1, viewState })))));
    cases.push(...["loaded", "first-run", "recovery"].map((viewState) => ({ width: 480, larger: false, colorScheme: "light", scale: 2, viewState })));
    cases.push({ width: 480, larger: false, colorScheme: "light", scale: 2, shortcutNotice: true });
    cases.push(...[720, 480].flatMap((width) => [false, true].flatMap((larger) =>
      ["single", "expanded", "failed", "warnings", "undo", "copied", "rtl", "forms", "recents", "receipt"].map((shelfDetails) => ({ width, larger, colorScheme: "light", scale: 1, shelfDetails })))));
    cases.push(...["single", "expanded", "failed", "warnings", "undo", "copied", "rtl", "forms", "recents", "receipt"].map((shelfDetails) => ({ width: 480, larger: false, colorScheme: "light", scale: 2, shelfDetails })));
  }
  for (const { width, larger, colorScheme, scale, shelfDetails = null, startupNotice = false, largeNotice = false, pointerNotice = null, viewState = "loaded", shortcutNotice = false } of cases) {
    const small = width === 480;
    const height = small ? 360 : largeNotice || pointerNotice ? 480 : Math.round(480 * (larger ? 1.15 : 1));
    const page = await browser.newPage({ viewport: { width, height }, colorScheme, reducedMotion: shelfDetails === "copied" && scale === 2 ? "reduce" : "no-preference" });
    const caseLabel = `${width}/${larger ? "larger" : "normal"}/${colorScheme}/scale-${scale}/${shelfDetails ? `shelf-${shelfDetails}` : shortcutNotice ? "shortcut-notice" : startupNotice ? "startup-notice" : largeNotice ? "large-notice" : pointerNotice ? `pointer-${pointerNotice}` : viewState}`;
    const waitForCheck = (check, predicate, arg) => waitForLayout(page, caseLabel, check, predicate, arg);
    const errors = [], resizes = [];
    const actions = page.getByRole("dialog", { name: "Actions", exact: true });
    const actionSearch = actions.getByRole("combobox", { name: "Search actions", exact: true });
    const formatDialog = page.getByRole("dialog", { name: "Format", exact: true });
    const formatSearch = formatDialog.getByRole("combobox", { name: "Search formats", exact: true });
    const keysDialog = page.getByRole("dialog", { name: "Keyboard Shortcuts", exact: true });
    page.setDefaultTimeout(5000);
    page.on("pageerror", (error) => errors.push(error.message));
    await page.exposeFunction("fixturePreview", citationPreview);
    await page.exposeFunction("fixtureSizing", (command) => { resizes.push(command); });
    await page.addInitScript(({ larger, scale, startupNotice, largeNotice, pointerNotice, viewState, shortcutNotice, shelfDetails, formatFailure, entryWarning }) => {
      if (scale !== 1) document.addEventListener("DOMContentLoaded", () => { document.documentElement.style.fontSize = `${scale * 100}%`; });
      Object.defineProperty(navigator, "platform", { value: "MacIntel" });
      let callback = 0;
      const callbacks = new Map(), listeners = new Map();
      let undoTicket = null, refuseUndo = true, activityTicket = 0, previewNumber = 0;
      const prepared = new Map();
      let recentHistory = shelfDetails === "recents";
      const row = (i, recent) => ({ revision: "1", id: { library: "invented.bib", key: `synthetic${i}` }, cite: `synthetic-cite-${i}`, source: "invented.bib", key: `synthetic${i}`, title: shelfDetails === "failed" ? `Invented reference ${i}. ${"A synthetic long title. ".repeat(30)}`.trim() : `Invented reference ${i}`, authors: "Aster", first_author: "Aster", author_count: 1, year: "2026", container: null, item_type: "article-journal", partial: shelfDetails === "warnings" && i === 0, matched: ["title"], ...(recent ? { recent } : {}) });
      if (shelfDetails === "rtl") document.addEventListener("DOMContentLoaded", () => { document.documentElement.dir = "rtl"; });
      window.fixtureWindowReset = () => {
        undoTicket = 7;
        const event = "picker:window-reset";
        const ids = [...listeners].filter(([, name]) => name === event).map(([id]) => id);
        if (!ids.length) throw Error("Synthetic reset listener unavailable");
        for (const id of ids) callbacks.get(id)?.({ event, id, payload: { revision: 7, undo: 7 } });
      };
      const preferences = { output: shelfDetails === "warnings" ? "ieee" : shelfDetails === "forms" ? "apa" : "pandoc", density: "comfortable", larger_text: larger, paste: false, menu_bar: true };
      const library = { state: "loaded", revision: "1", has_snapshot: true, zotero: false, name: "invented.bib", snapshot_name: "invented.bib", references: 14, warnings: 0, error: null, problem: null, note: null, settings_notice: startupNotice ? "Synthetic startup settings notice." : null };
      if (viewState === "first-run") Object.assign(library, { state: "none", has_snapshot: false, name: null, snapshot_name: null, references: 0 });
      if (viewState === "empty-library") library.references = 0;
      if (viewState === "loading") Object.assign(library, { state: "loading", has_snapshot: false, references: 0 });
      if (viewState === "recovery") Object.assign(library, { state: "error", has_snapshot: false, references: 0, problem: "missing", error: "The invented library file is unavailable" });
      window.fixtureNotice = (shown) => {
        const event = pointerNotice === "progress" ? "update:progress" : "library:changed";
        const ids = [...listeners].filter(([, name]) => name === event).map(([id]) => id);
        if (!ids.length) throw Error("Synthetic notice listener unavailable");
        const payload = pointerNotice === "progress"
          ? { attempt: 1, revision: 1, received: 25, total: 100, phase: "downloading" }
          : { ...library, settings_notice: shown ? "Synthetic asynchronous settings notice." : null };
        for (const id of ids) callbacks.get(id)?.({ event, id, payload });
      };
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_event, id) => listeners.delete(id) };
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
        transformCallback: (handler) => { const id = ++callback; callbacks.set(id, handler); return id; }, unregisterCallback: (id) => callbacks.delete(id),
        invoke: async (command, args) => {
          if (/fit_picker|set_size|set_position/.test(command)) {
            await window.fixtureSizing(command);
            throw Error("Content must never request native sizing");
          }
          if (command === "plugin:event|listen") { listeners.set(args.handler, args.event); return args.handler; }
          if (command === "plugin:event|unlisten") return;
          if (command === "picker_snapshot") return {
            presentation: 1, selection: null, library,
            preferences: { Ok: preferences },
            destination: { Ok: (await window.__TAURI_INTERNALS__.invoke("app_context", { request: { kind: "destination" } })).destination },
            recents: { Ok: await window.__TAURI_INTERNALS__.invoke("recent_references", { forget: false }) },
          };
          if (command === "picker_rendered") return null;
          if (command === "native_appearance") return "opaque";
          if (command === "picker_preferences") return preferences;
          if (command === "save_picker_preferences") { Object.assign(preferences, args.preferences); return 1; }
          if (command === "picker_preferences_saved") return { preferences };
          if (command === "app_context") return { destination: { app: shelfDetails === "recents" ? "Invented Writer" : null, app_id: shelfDetails === "recents" ? "invented.writer" : null, app_identity: null, find_open: false, usual_format: "apa", format: { output: { kind: "key", syntax: "pandoc", command: null }, id: "pandoc", from: "yours", kind: "keys" }, unreadable: false, can_paste: false, paste: null, paste_question: false, can_choose_paste: false }, writings: { writings: [], selected: null, session_only: true, context: "invented" }, project: null };
          if (command === "shortcut_status") return { shortcut: "CommandOrControl+Shift+Y", registered: true, error: shortcutNotice ? "Synthetic shortcut refusal" : null };
          if (command === "library_status") return library;
          if (command === "search" && args.query.text === "refuse") throw Error("synthetic search refusal");
          if (command === "recent_references") {
            if (args.forget) recentHistory = false;
            return [{ revision: "1", results: recentHistory ? Array.from({ length: 6 }, (_, i) => row(i, i < 3 ? "cited" : "added")) : [] }, recentHistory, false];
          }
          if (command === "search") return { revision: "1", results: args.query.text && args.query.text !== "no-match" ? Array.from({ length: 14 }, (_, i) => row(i)) : [],
            ...(args.query.interpret_locators && / p12$/.test(args.query.text) ? { interpretation: { search: "invented", locator: { term: "page", value: "12" }, typed: "p12" } } : {}) };
          if (command === "preview_file_citation" && args.intent.cancel) throw { code: "cancelled" };
          if (command === "preview_file_citation" && shelfDetails === "failed") throw { code: "failed", message: formatFailure };
          if (command === "preview_file_citation") {
            const ticket = `synthetic-ticket-${++previewNumber}`;
            const style = ["ieee", "apa"].includes(args.output) ? args.output : null;
            const segments = [{ item: null, text: "[" }];
            args.items.forEach((item, index) => {
              if (index) segments.push({ item: null, text: "; " });
              const page = item.locator_input?.text || item.locator?.value;
              const key = shelfDetails === "rtl" ? `${"مثال-".repeat(48)}${index}` : ["single", "receipt"].includes(shelfDetails) ? `${"invented-long-key-".repeat(16)}${index}` : item.id.key;
              const text = style === "ieee" ? "Aster, Invented reference, 2026."
                : style === "apa" ? item.form === "year-only" ? `(2026${page ? `, p. ${page}` : ""})` : item.form === "narrative" ? `Aster (2026${page ? `, p. ${page}` : ""})` : `(Aster, 2026${page ? `, p. ${page}` : ""})`
                : `${item.form === "year-only" ? "-" : ""}@${key}${page ? `, p. ${page}` : ""}`;
              segments.push({ item: index, text });
            });
            segments.push({ item: null, text: "]" });
            if (style) { segments.shift(); segments.pop(); }
            const preview = await window.fixturePreview(segments, { ticket, content_hash: "synthetic-hash", warnings: shelfDetails === "warnings" ? [entryWarning] : [] });
            prepared.set(ticket, { text: preview.text, items: args.items, style });
            return preview;
          }
          if (command === "citation_details") {
            const saved = prepared.get(args.ticket), item = saved.items[args.item];
            return { current_form: saved.style === "ieee" ? null : item.form || "normal", forms: [
              { form: "normal", example: saved.style ? "(Aster, 2026)" : "[@synthetic0]", reason: saved.style === "ieee" ? "This style copies a reference entry." : null },
              { form: "narrative", example: saved.style ? "Aster (2026)" : "@synthetic0", reason: saved.items.length > 1 ? "Cite this reference alone for Name in the sentence." : saved.style === "ieee" ? "This style copies a reference entry." : null },
              { form: "year-only", example: saved.style ? "(2026)" : "[-@synthetic0]", reason: saved.style === "ieee" ? "This style cannot show Year only." : null },
            ] };
          }
          if (command === "deliver_citation") {
            const saved = prepared.get(args.ticket);
            return { outcome: "retained", reason: "pinned", copied: { text: saved.text, summary: shelfDetails === "receipt" ? { text: saved.text.slice(0, 119) + "…", more: saved.items.length - 1 } : null,
              warnings: largeNotice ? Array.from({ length: 20 }, (_, i) => `Invented copy warning ${i + 1}: check the reference metadata.`) : [] } };
          }
          if (command === "login_item") return { name: "Ibis", enabled: false, problem: null };
          if (command === "update_checks") return null;
          if (command === "update_available") return false;
          if (command === "update_picker_activity") return args.ticket === null ? ++activityTicket : args.ticket === activityTicket ? activityTicket : null;
          if (command === "set_pinned") return;
          if (command === "read_window_position_undo") return undoTicket;
          if (command === "dismiss_window_position_undo") { if (args.revision === undoTicket) undoTicket = null; return; }
          if (command === "undo_window_position") {
            if (args.revision !== undoTicket) return false;
            if (refuseUndo) { refuseUndo = false; return false; }
            undoTicket = null;
            return true;
          }
          throw Error(`Unexpected synthetic IPC: ${command}`);
        },
      };
    }, { larger, scale, startupNotice, largeNotice, pointerNotice, viewState, shortcutNotice, shelfDetails, formatFailure: noticeText.formatting, entryWarning: noticeText.entryWarning });
    await page.goto(base.href);
    await page.locator("main").waitFor();
    await waitForCheck("text-size-applied", (larger) => document.documentElement.dataset.textSize === (larger ? "larger" : "normal"), larger);
    await page.evaluate(() => document.fonts.ready);
    const scan = async () => {
      const issues = await page.evaluate(() => {
      const main = document.querySelector("main"), bounds = main.getBoundingClientRect();
      const issues = [];
      if (document.documentElement.scrollHeight > innerHeight + 1 || document.documentElement.scrollTop || document.body.scrollTop || main.scrollTop) issues.push("window scrolls");
      const active = document.querySelector(".inspector") ?? main;
      const scrollers = [...active.querySelectorAll("*")].filter((node) => /auto|scroll/.test(getComputedStyle(node).overflowY) && node.clientHeight > 0 && node.scrollHeight > node.clientHeight + 1);
      // The drawer and the result list occupy separate rows and can each scroll.
      for (const [surface, withinDrawer] of [["picker content", false], ["citation drawer", true]]) {
        const nested = scrollers.filter((node) => Boolean(node.closest(".ui-drawer")) === withinDrawer);
        if (nested.length > 1) issues.push(`multiple scrollbars in ${surface}: ${nested.map((node) => `${node.className}:${node.clientHeight}/${node.scrollHeight}`).join(", ")}`);
      }
      for (const button of main.querySelectorAll("footer button")) {
        if (!button.getClientRects().length) continue;
        const rect = button.getBoundingClientRect();
        if (rect.bottom > Math.min(innerHeight, bounds.bottom) + 1 || rect.top < Math.max(0, bounds.top) || rect.left < 0 || rect.right > innerWidth + 1) issues.push("footer action clipped");
      }
      const search = main.querySelector(".search-bar").getBoundingClientRect();
      if (search.top < 0 || search.bottom > innerHeight + 1) issues.push("search clipped");
      if (bounds.top !== 0 || bounds.bottom > innerHeight + 1) issues.push("main exceeds frame");
      return issues;
      });
      if (!await page.evaluate(hasMiddleViewport)) issues.push("middle viewport collapsed");
      if (!await page.evaluate(isWholeShelf)) issues.push("shelf clipped or scrolling");
      return issues;
    };
    const checkScan = async (check) => assert.deepEqual(await scan(), [], `${caseLabel}: ${check}`);
    const reachable = async (control) => {
      await control.scrollIntoViewIfNeeded();
      return control.evaluate((node) => {
        const band = node.closest(".shelf");
        if (band) {
          const rect = node.getBoundingClientRect(), frame = band.getBoundingClientRect();
          return rect.top >= frame.top - 1 && rect.bottom <= frame.bottom + 1 && rect.left >= frame.left - 1 && rect.right <= frame.right + 1;
        }
        const region = node.closest(".ui-drawer, .inspector, .picker-content, .ui-notice-line");
        if (!region) return false;
        const owner = [node.closest(".inspector-document"), node.closest(".inspector-column"), node.closest(".inspector-body"), node.closest(".results-area"), region]
          .find((part) => part && /auto|scroll/.test(getComputedStyle(part).overflowY)) ?? region;
        const middle = region.getBoundingClientRect(), bounds = owner.getBoundingClientRect();
        const top = Math.max(0, middle.top, bounds.top), bottom = Math.min(innerHeight, middle.bottom, bounds.bottom);
        const rect = node.getBoundingClientRect();
        if (rect.left < Math.max(0, middle.left, bounds.left) - 1 || rect.right > Math.min(innerWidth, middle.right, bounds.right) + 1 || bottom <= top) return false;
        if (rect.height <= bottom - top) return rect.top >= top - 1 && rect.bottom <= bottom + 1;
        // A choice taller than the viewport is still readable in full only
        // if scrolling can actually expose both ends. Test those positions.
        owner.scrollTop += rect.top - top;
        const start = node.getBoundingClientRect();
        const startVisible = start.top >= top - 1 && start.top < bottom;
        owner.scrollTop += start.bottom - bottom;
        const end = node.getBoundingClientRect();
        return startVisible && end.bottom <= bottom + 1 && end.bottom > top;
      });
    };
    if (viewState !== "loaded") {
      // The delayed opening screen exposes its library name on the progress bar.
      if (viewState === "loading") await page.getByRole("progressbar", { name: "Opening invented.bib…", exact: true }).waitFor();
      else {
        await page.getByRole("option").last().waitFor();
        for (const choice of await page.getByRole("option").all()) assert.equal(await reachable(choice), true, `${caseLabel}: every setup/recovery choice reachable`);
      }
      await checkScan("whole search/footer and one scroller");
      await page.getByRole("button", { name: "More", exact: true }).click();
      await actions.waitFor();
      await dismissMenu(actions, actionSearch);
      assert.deepEqual(page.viewportSize(), { width, height }, "choice/loading menus keep the opening frame");
      assert.deepEqual(resizes, [], "no native size requests from content");
      assert.deepEqual(errors, [], "no page errors");
      await page.close(); profiles += 1; continue;
    }
    if (shelfDetails === "recents") {
      await page.getByRole("heading", { name: "Cited here recently", exact: true }).waitFor();
      await page.getByRole("heading", { name: "Recently added", exact: true }).waitFor();
      const search = page.getByLabel("Search references", { exact: true });
      assert.equal(await page.getByRole("option").count(), 6, "recents use the ordinary combined result list");
      await search.press("ArrowDown"); await search.press("ArrowDown"); await search.press("ArrowDown");
      assert.equal(await page.getByRole("option", { selected: true }).getAttribute("id"), "result-3", "arrows cross the two headings without a second list");
      await search.press("Shift+Enter");
      await search.fill("invented p12");
      const token = page.getByRole("group", { name: "Using page 12", exact: true });
      await token.waitFor();
      assert.equal(await token.evaluate((node) => Boolean(node.closest(".search-field"))), true, "query Page token stays beside Search");
      for (const apply of await token.getByRole("button", { name: /^Apply locator to/ }).all()) await apply.click({ trial: true });
      await token.getByRole("button", { name: "Search as typed", exact: true }).click();
      await token.waitFor({ state: "detached" });
      await checkScan("recents and the query-page token keep the fixed bands whole");
      await page.getByRole("button", { name: "More", exact: true }).click();
      await actions.getByRole("option", { name: "Forget Recent Citations", exact: true }).click();
      await actions.waitFor({ state: "detached" });
      await page.getByRole("heading", { name: "Cited here recently" }).waitFor({ state: "detached" });
      assert.equal(await page.evaluate(() => localStorage.getItem("ibis-citation-history")), null, "recents never use webview storage");
      assert.deepEqual(resizes, [], "recents never request native sizing");
      assert.deepEqual(errors, [], "no page errors");
      await page.close(); profiles += 1; continue;
    }
    await page.getByText("Type to find a reference", { exact: true }).waitFor();
    await checkScan("steady empty frame");
    assert.equal(await reachable(page.locator(".empty-description")), true, "empty hint is reachable without clipping");
    if (!small) assert.equal(await page.locator(".picker-content").evaluate((node) => node.scrollHeight <= node.clientHeight + 1), true, "default empty frame needs no scrollbar");
    const wholeNotice = async (check, text) => {
      // Both the locator and geometry oracle must select the exact same notice.
      const notice = page.getByRole("alert").and(page.getByText(text, { exact: true })).first();
      await waitForCheck(check, isWholeNotice, text);
      assert.equal(await notice.isVisible(), true, `${caseLabel}: ${check} visible`);
      await checkScan("whole notice keeps search/footer and one scroller");
    };
    if (startupNotice) await wholeNotice("startup-notice-whole", noticeText.startup);
    const frame = page.viewportSize(), before = resizes.length;
    await page.getByRole("button", { name: "More", exact: true }).click();
    await actions.waitFor();
    await actionSearch.press("End");
    await actions.getByRole("option", { name: /^Quit/ }).waitFor({ state: "visible" });
    await actionSearch.press("Home");
    await dismissMenu(actions, actionSearch);
    assert.deepEqual(page.viewportSize(), frame, "More/Escape preserve frame");
    assert.equal(resizes.length, before, "menus never request native sizing");
    const search = page.getByLabel("Search references", { exact: true });
    await search.press("Meta+/");
    await keysDialog.waitFor();
    assert.deepEqual(page.viewportSize(), frame, "the keys sheet keeps the opening frame");
    await keysDialog.press("Escape");
    await keysDialog.waitFor({ state: "detached" });
    await page.getByRole("button", { name: /^Citation format/ }).click();
    await formatDialog.waitFor();
    await dismissMenu(formatDialog, formatSearch);
    assert.deepEqual(page.viewportSize(), frame, "the format pop-up keeps the opening frame");
    if (!small) {
      await search.fill("refuse");
      await wholeNotice("failed-search-notice-whole", noticeText.failedSearch);
      await search.fill("");
      await page.getByText("Type to find a reference", { exact: true }).waitFor();
    }
    await page.getByRole("button", { name: "More", exact: true }).click();
    await actions.getByRole("option", { name: "Keep Window Open", exact: true }).click();
    await actions.waitFor({ state: "detached" });
    await page.getByRole("button", { name: "Keep Window Open", exact: true, pressed: true }).waitFor();
    await search.fill("no-match");
    await page.getByText("No matching references", { exact: true }).waitFor();
    assert.deepEqual(page.viewportSize(), frame, "no matches and the pin keep the opening frame");
    await search.fill("invented");
    // More's box is the oracle: no action label, Alt or absent action moves it.
    if (!shelfDetails && viewState === "loaded" && !startupNotice && !largeNotice && !pointerNotice && !shortcutNotice) {
      await page.getByRole("button", { name: /^Copy/ }).first().waitFor();
      const footer = await page.evaluate(async () => {
        const rect = (node) => { const { left, right, top } = node.getBoundingClientRect(); return { left, right, top }; };
        const moreBox = () => rect(document.querySelector(".library-bar > .more button"));
        const action = document.querySelector(".footer-action"), label = action.querySelector(".key-hint-label");
        const original = label.textContent, boxes = [moreBox()], ends = [];
        const settle = async () => { dispatchEvent(new Event("resize")); for (let frame = 0; frame < 3; frame += 1) await new Promise(requestAnimationFrame); };
        for (const text of ["Copy IEEE entry", "Copy 2 IEEE entries", "Paste into Claude · IEEE entry", `Paste into ${"an invented app ".repeat(12)}· IEEE entry`]) {
          label.textContent = text;
          await settle();
          boxes.push(moreBox()); ends.push(action.getBoundingClientRect().right);
        }
        const folded = document.querySelector(".library-bar").hasAttribute("data-hints-compact") || getComputedStyle(label).display === "none";
        const truncated = folded || label.scrollWidth > label.clientWidth + 1 && getComputedStyle(label).textOverflow === "ellipsis";
        const clear = action.getBoundingClientRect().right <= boxes[0].left + 1;
        label.textContent = original;
        action.closest(".enter-hints").style.display = "none";
        await settle();
        boxes.push(moreBox());
        action.closest(".enter-hints").style.display = "";
        return { boxes, ends, truncated, clear };
      });
      for (const box of footer.boxes) assert.deepEqual(box, footer.boxes[0], `${caseLabel}: More stays put for any action`);
      assert.ok(footer.truncated, `${caseLabel}: a long action label truncates, or folds to keys by width`);
      assert.ok(footer.clear, `${caseLabel}: the action never reaches More`);
      for (const end of footer.ends) assert.ok(Math.abs(end - footer.ends[0]) < 1, `${caseLabel}: the action keeps its end against More`);
      const steady = () => page.evaluate(() => {
        const { left, right, top } = document.querySelector(".library-bar > .more button").getBoundingClientRect();
        return { left, right, top, height: document.querySelector("footer").getBoundingClientRect().height };
      });
      const before = await steady();
      await page.keyboard.down("Alt");
      await page.waitForFunction(() => document.querySelectorAll(".enter-hints > *").length > 1 || !document.querySelector(".enter-hints")?.getClientRects().length);
      await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
      const held = await steady();
      const covered = await page.evaluate(() => {
        const more = document.querySelector(".library-bar > .more button").getBoundingClientRect();
        const row = document.querySelector(".enter-hints");
        const bound = row.getBoundingClientRect(), clipped = getComputedStyle(row).overflow === "hidden";
        return [...row.querySelectorAll("button")].some((button) => {
          const box = button.getBoundingClientRect(), right = clipped ? Math.min(box.right, bound.right) : box.right, left = clipped ? Math.max(box.left, bound.left) : box.left;
          return box.width > 0 && right > more.left + 1 && left < more.right - 1;
        });
      });
      assert.equal(covered, false, `${caseLabel}: Alt's actions never cover More`);
      await page.keyboard.up("Alt");
      assert.deepEqual(held, before, `${caseLabel}: Alt moves neither More nor the footer's height`);
    }
    await page.getByRole("option").last().waitFor();
    await checkScan("results");
    assert.deepEqual(page.viewportSize(), frame, "typing results keeps the opening frame");
    const seated = () => waitForCheck("inspector-seated-beside-the-list", isSeatedInspector);
    const openEditor = async () => {
      await shelfControl(page, /^Edit /).first().click();
      const inspector = page.getByRole("dialog", { name: /^Citation details for/ });
      await inspector.waitFor();
      const pageField = inspector.getByRole("textbox", { name: "Page", exact: true });
      assert.equal(await pageField.evaluate((node) => document.activeElement === node), true, "opening a token focuses Page");
      await pageField.press("Tab");
      assert.equal(await page.evaluate(() => document.activeElement?.closest('[role="dialog"]') !== null), true, "Tab moves through the details");
      await inspector.waitFor();
      return inspector;
    };
    const closeEditor = async (inspector) => {
      await page.keyboard.press("Escape");
      await inspector.waitFor({ state: "detached" });
    };
    const formMenu = async (inspector) => {
      await inspector.getByRole("button", { name: /^Show as / }).click();
      const menu = page.getByRole("menu");
      await menu.waitFor();
      return menu;
    };
    const steady = () => page.evaluate(() => [".inspector-column", ".inspector-reference", ".shelf"].map((part) => {
      const { top, left, width, height } = document.querySelector(part).getBoundingClientRect();
      return [top, left, width, height];
    }));
    if (shelfDetails === "forms") {
      const inspector = await openEditor();
      const pageField = inspector.getByRole("textbox", { name: "Page", exact: true });
      await pageField.focus();
      const before = await steady();
      for (const value of ["1", "12", "12–15", "12–15, 17, 19"]) { await pageField.fill(value); await page.evaluate(() => new Promise(requestAnimationFrame)); assert.deepEqual(await steady(), before, "nothing moves while typing a page"); }
      await pageField.fill("");
      let menu = await formMenu(inspector);
      await menu.getByText("(Aster, 2026)", { exact: true }).waitFor();
      await menu.getByRole("menuitemradio", { name: "Year only", exact: true }).click();
      await page.locator(".shelf .preview-text").filter({ hasText: /^\(2026\)$/ }).waitFor();
      await inspector.getByRole("textbox", { name: "Page", exact: true }).fill("9");
      await page.locator(".shelf .preview-text").filter({ hasText: /^\(2026, p\. 9\)$/ }).waitFor();
      await closeEditor(inspector);
      await search.press("ArrowDown"); await search.press("Shift+Enter");
      const mixed = await openEditor();
      menu = await formMenu(mixed);
      const narrative = menu.getByRole("menuitemradio", { name: "Name in the sentence", exact: true });
      assert.equal(await narrative.getAttribute("aria-disabled"), "true", "an unsupported group form is dimmed");
      await menu.getByText("Cite this reference alone for Name in the sentence.", { exact: true }).waitFor();
      await page.keyboard.press("Escape");
      await menu.waitFor({ state: "detached" });
      await closeEditor(mixed);
      await checkScan("current-style examples and true Year only keep one shelf line");
      assert.deepEqual(resizes, [], "forms never request native sizing");
      assert.deepEqual(errors, [], "no page errors");
      await page.close(); profiles += 1; continue;
    }
    if (shelfDetails === "receipt") {
      for (let i = 0; i < 5; i++) { if (i) await search.press("ArrowDown"); await search.press("Shift+Enter"); }
      await search.press("Enter");
      const receipt = page.locator(".copy-notice .copy-receipt");
      await receipt.getByText("+4 more", { exact: true }).waitFor();
      assert.equal(await reachable(receipt), true, "the summary and remaining-reference count are reachable");
      assert.equal(await receipt.locator("code").evaluate((node) => { const excerpt = node.querySelector(".copy-receipt-excerpt").getBoundingClientRect(), more = node.querySelector(".copy-receipt-more").getBoundingClientRect(); return getComputedStyle(node).whiteSpace === "nowrap" && Math.abs(excerpt.top - more.top) < 1 && more.right <= node.getBoundingClientRect().right + 1; }), true, "the citation stays one line and keeps its remaining count in view");
      await checkScan("the receipt summary keeps the shelf one line");
      assert.deepEqual(errors, [], "no page errors");
      await page.close(); profiles += 1; continue;
    }
    if (shelfDetails === "undo") {
      const band = await page.locator("main > footer .shelf").boundingBox();
      await search.press("Shift+Enter");
      await shelfControl(page, /^Edit /).first().press("Backspace");
      const removal = page.locator(".notice-slot > .notice-band").first();
      await removal.getByText(/^Removed /).waitFor();
      await page.evaluate(() => window.fixtureWindowReset());
      const undo = page.locator(".notice-slot > .notice-band").nth(1).getByRole("button", { name: /^Undo/ });
      await undo.waitFor();
      assert.equal(await search.evaluate((node) => document.activeElement === node), true, "Reset's Undo notice leaves typing focus in Search");
      await waitForCheck("independent-undo-actions-whole-and-uncovered", () => {
        const bands = [...document.querySelectorAll(".notice-slot > .notice-band")].map((node) => node.getBoundingClientRect());
        const footer = document.querySelector("main > footer").getBoundingClientRect();
        return bands.length === 2 && bands[0].width === 0 && bands[1].top >= footer.top && bands[1].bottom <= footer.bottom;
      });
      await undo.click();
      await page.getByRole("alert").and(page.getByText("Could not undo. Try again.", { exact: true })).waitFor();
      assert.equal(await undo.isEnabled(), true, "a refused Undo stays visible and retryable");
      await undo.click();
      await undo.waitFor({ state: "detached" });
      assert.equal(await search.evaluate((node) => document.activeElement === node), true, "successful retry returns focus to Search");
      await removal.getByRole("button", { name: /^Undo/ }).click();
      await removal.waitFor({ state: "detached" });
      assert.equal(await page.locator('[role="option"][data-citation-selected]').count(), 1, "undoing the window leaves the independent reference Undo intact");
      assert.deepEqual(await page.locator("main > footer .shelf").boundingBox(), band, "Undo feedback does not move the shelf");
      await checkScan("Undo feedback keeps fixed bands and one scroller");
      assert.deepEqual(page.viewportSize(), frame, "Undo feedback keeps the fixture's frame");
      assert.deepEqual(resizes, [], "no content-driven native sizing");
      assert.deepEqual(errors, [], "no page errors");
      await page.close(); profiles += 1; continue;
    }
    if (shelfDetails === "copied") {
      const text = await page.locator("main > footer .shelf .preview-text").textContent();
      await search.press("Enter");
      await page.getByRole("status", { name: "Copied", exact: true }).waitFor();
      assert.equal(await page.locator("main > footer .shelf .preview-text").textContent(), text, "Copied confirms the exact receipt");
      assert.equal(await page.locator(".copy-notice p").count(), 0, "the shelf confirms each copy once");
      await waitForCheck("matching-copied-beaks", () => {
        const open = document.querySelector(".shelf-mark-open").getBoundingClientRect();
        const close = document.querySelector(".shelf-mark-close").getBoundingClientRect();
        const text = document.querySelector(".shelf .preview-text").getBoundingClientRect();
        return Math.abs(open.width - close.width) <= 1 && Math.abs(open.height - close.height) <= 1 &&
          Math.abs((text.left - open.right) - (close.left - text.right)) <= 1;
      });
      if (scale === 2) assert.equal(await page.locator(".shelf").evaluate((node) => getComputedStyle(node).animationName), "none", "Reduce Motion shows only the Copied end state");
      await checkScan("Copied keeps one whole shelf line");
      await search.fill("newer");
      await page.getByRole("status", { name: "Copied", exact: true }).waitFor({ state: "detached" });
      assert.deepEqual(resizes, [], "Copied never requests native sizing");
      assert.deepEqual(errors, [], "no page errors");
      await page.close(); profiles += 1; continue;
    }
    if (shelfDetails === "single" || shelfDetails === "rtl") {
      await search.press("Shift+Enter");
      const band = await page.locator("main > footer .shelf").boundingBox();
      const token = shelfControl(page, /^Edit /).first();
      await token.hover();
      const remove = shelfControl(page, "Remove synthetic0 from the selection");
      await remove.waitFor({ state: "visible" });
      await page.waitForTimeout(300); // The chip grows to make room for it.
      assert.equal(await remove.evaluate((node) => {
        const rect = node.getBoundingClientRect();
        const text = node.closest(".citation-token").querySelector(".preview-text").getBoundingClientRect();
        const size = rect.width * 2 / 3;
        const top = rect.top + (rect.height - size) / 2, left = rect.left + (rect.width - size) / 2;
        return Math.abs(rect.width - rect.height) <= 1 && rect.width >= 16 &&
          (top + size <= text.top + 1 || left + size <= text.left + 1 || top >= text.bottom - 1 || left >= text.right - 1);
      }), true, "the square remove button's glyph stays outside the long key's text at every text size/direction");
      await remove.click();
      assert.equal(await page.getByRole("dialog").count(), 0, "the remove badge never opens a dialog");
      await page.getByRole("button", { name: /^Undo/ }).click();
      assert.equal(await page.locator('[role="option"][data-citation-selected]').count(), 1, "Undo restores the removed reference");
      const dialog = await openEditor();
      const fullCitation = dialog.getByRole("region", { name: "Full citation", exact: true });
      assert.equal(await fullCitation.textContent(), await token.locator(".preview-text").textContent(), "the single-reference menu keeps the entire citation available without hover");
      assert.equal(await fullCitation.getAttribute("tabindex"), "0", "Tab reaches the complete citation without hover");
      assert.equal(await reachable(fullCitation), true, "the complete long/RTL citation is reachable in the panel");
      await dialog.getByRole("textbox", { name: "Page", exact: true }).fill("iv–vi");
      const forms = await formMenu(dialog);
      assert.equal(await forms.getByRole("menuitemradio").count(), 3, "all three forms are in the Show as menu");
      await page.keyboard.press("Escape");
      await forms.waitFor({ state: "detached" });
      assert.deepEqual(await page.locator("main > footer .shelf").boundingBox(), band, "the long citation and panel never grow the shelf");
      await closeEditor(dialog);
      const reopened = await openEditor();
      assert.equal(await reopened.getByRole("textbox", { name: "Page", exact: true }).inputValue(), "iv–vi", "close/reopen keeps the page");
      await closeEditor(reopened);
      await token.focus();
      assert.equal(await remove.isVisible(), false, "keyboard focus never shows the hover badge");
      await token.press("Backspace");
      await page.getByRole("button", { name: /^Undo/ }).waitFor();
      await checkScan("long/RTL text and removal keep the shelf whole");
      assert.deepEqual(resizes, [], "no native size requests from the shelf");
      assert.deepEqual(errors, [], "no page errors");
      await page.close(); profiles += 1; continue;
    }
    if (shelfDetails) {
      let beforeShelf = await page.locator("main > footer .shelf").boundingBox();
      let dialog;
      if (shelfDetails === "expanded") {
        for (let i = 0; i < 9; i++) { if (i) await search.press("ArrowDown"); await search.press("Shift+Enter"); }
        beforeShelf = await page.locator("main > footer .shelf").boundingBox();
        const tokens = page.locator("main > footer .shelf .citation-token-button");
        await tokens.nth(8).waitFor({ state: "attached" });
        assert.equal(await tokens.count(), 9, "the citation has one engine-owned token per reference");
        await tokens.first().focus(); await tokens.first().press("ArrowRight");
        assert.equal(await tokens.nth(1).evaluate((node) => document.activeElement === node), true, "arrow selection follows citation order");
        await tokens.nth(1).press("Space");
        await page.getByRole("textbox", { name: "Page", exact: true }).waitFor();
        await closeEditor(page.getByRole("region", { name: /^Citation details for/ }));
        const count = shelfControl(page, "9 references");
        await count.click();
        const menu = page.getByRole("menu");
        await menu.waitFor();
        const items = menu.getByRole("menuitemradio");
        assert.equal(await items.count(), 9, "the count lists every chosen reference");
        await items.nth(8).click();
        dialog = page.getByRole("region", { name: /^Citation details for/ });
        await dialog.waitFor();
        await seated();
      } else if (shelfDetails === "warnings") {
        await search.press("Shift+Enter");
        const warnings = shelfControl(page, /2 warnings.*Reference entry.*Closest matches/);
        await warnings.waitFor();
        await warnings.click({ trial: true });
        beforeShelf = await page.locator("main > footer .shelf").boundingBox();
        assert.equal(await reachable(warnings), true, "the warnings control stays reachable from the shelf");
        const folded = await page.locator("main > footer .shelf").getAttribute("data-folded") !== null;
        assert.equal(await warnings.getByText(folded ? "! 2" : "2 warnings", { exact: true }).isVisible(), true, "warning and closest-match choices have a visible cue before opening");
        await warnings.press("Space");
        dialog = page.getByRole("region", { name: "Citation warnings", exact: true });
        await dialog.waitFor();
        await seated();
        for (const meaning of [dialog.getByRole("heading", { name: "Reference entry", exact: true }), dialog.getByRole("heading", { name: "Closest matches", exact: true }),
          dialog.getByText(noticeText.entryWarning, { exact: true }), dialog.getByText(/IEEE numbers depend on your whole document/), dialog.getByText(/only some search words matched/)]) {
          assert.equal(await reachable(meaning), true, "every warning, reference-entry explanation and closest-match provenance is reachable");
        }
      } else {
        const shelfReason = page.locator("main > footer .shelf .shelf-output p");
        await shelfReason.waitFor();
        assert.equal(await shelfReason.textContent(), noticeText.formatting, "the reason appears beside the failed citation before Details opens");
        assert.equal(await shelfReason.getAttribute("role"), "alert", "the shelf announces the refusal once, before Details");
        assert.equal(await search.evaluate((node) => document.activeElement === node), true, "a refusal never takes focus from Search");
        assert.equal(await reachable(shelfReason), true, "the refusal line stays visible in the fixed shelf");
        await shelfControl(page, "Details").click();
        dialog = page.getByRole("region", { name: /^Citation details for/ });
        await dialog.waitFor();
        await seated();
        assert.equal(await reachable(dialog.getByRole("heading", { level: 3 })), true, "both ends of a long reference title are reachable");
        assert.equal(await reachable(dialog.getByText(noticeText.formatting, { exact: true })), true, "both ends of the full refusal are reachable");
      }
      await checkScan("details leave whole fixed bands and one active scroller");
      const shelf = await page.locator("main > footer .shelf").boundingBox();
      assert.deepEqual(shelf, beforeShelf, "opening details does not grow or move the shelf");
      await closeEditor(dialog);
      await checkScan("closing details restores the one browsing scroller");
      assert.deepEqual(page.viewportSize(), frame, "shelf details never change the window frame");
      assert.deepEqual(resizes, [], "no native size requests from content");
      assert.deepEqual(errors, [], "no page errors");
      await page.close(); profiles += 1; continue;
    }
    if (pointerNotice) {
      await waitForCheck("pointer-steady-frame", (height) => innerHeight === height, height);
      await page.getByRole("region", { name: "Preview" }).waitFor();
      await page.locator(".results-area").evaluate((node) => { node.scrollTop = 380; });
      await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const row = page.locator("#result-8");
      await row.getByText("Invented reference 8", { exact: true }).click();
      await search.evaluate((node) => { node.focus({ preventScroll: true }); node.setSelectionRange(2, 5); });
      await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      assert.equal(await page.locator(".results-area").evaluate((node) => node.scrollTop), 380, "pointer browsing retains offset 380");
      let top = await row.evaluate((node) => node.getBoundingClientRect().top);
      const anchored = (top) => {
        const row = document.querySelector("#result-8"), rect = row.getBoundingClientRect();
        const port = row.closest(".picker-content").getBoundingClientRect();
        const search = document.querySelector("#search");
        return row.getAttribute("aria-selected") === "true" && Math.abs(rect.top - top) <= 1 && rect.top >= port.top - 1 && rect.bottom <= port.bottom + 1 &&
          document.activeElement === search && search.selectionStart === 2 && search.selectionEnd === 5;
      };
      const owners = () => page.evaluate(() => [document.querySelector("main"), document.querySelector(".picker-content"), document.querySelector(".results-area")]
        .flatMap((node, index) => /auto|scroll/.test(getComputedStyle(node).overflowY) && node.clientHeight > 0 && node.scrollHeight > node.clientHeight + 1 ? [index] : []));
      await page.evaluate(() => window.fixtureNotice(true));
      await waitForCheck("pointer-notice-appeared", () => document.querySelector(".ui-notice-line .ui-line-notice") !== null);
      await waitForCheck("pointer-notice-appear-anchor", anchored, top);
      assert.deepEqual(await owners(), [2], "a notice takes its own line and leaves the results scroller as it was");
      await checkScan("pointer notice keeps search/footer whole and one scroller");
      // Progress has no clear event. Settings notices exercise the real appear /
      // clear path, including browsing to a newer place before they clear.
      if (pointerNotice === "settings") {
        await page.locator(".results-area").evaluate((node) => { node.scrollTop += 60; });
        top -= 60;
        await waitForCheck("pointer-notice-browsed", anchored, top);
        await page.evaluate(() => window.fixtureNotice(false));
        await waitForCheck("pointer-notice-cleared", () => document.querySelector(".ui-notice-line .ui-line-notice") === null);
        await waitForCheck("pointer-notice-clear-anchor", anchored, top);
        assert.deepEqual(await owners(), [2], "clearing restores only the results scroller");
        await checkScan("cleared notice keeps search/footer whole and one scroller");
      }
      for (let i = 0; i < 5; i++) await search.press("ArrowDown");
      await waitForCheck("pointer-keyboard-takeover-reveals", () => {
        const row = document.querySelector("#result-13"), rect = row.getBoundingClientRect();
        const area = row.closest(".results-area"), middle = area.parentElement;
        const owner = /auto|scroll/.test(getComputedStyle(area).overflowY) ? area : middle;
        const port = owner.getBoundingClientRect();
        return row.getAttribute("aria-selected") === "true" && rect.top >= port.top - 1 && rect.bottom <= port.bottom + 1;
      });
      await checkScan("keyboard reveal keeps search/footer whole and one scroller");
      assert.deepEqual(resizes, [], "no native size requests from content");
      assert.deepEqual(errors, [], "no page errors");
      await page.close(); profiles += 1; continue;
    }
    if (largeNotice) {
      await page.locator(".shelf .shelf-citation").filter({ hasText: /^\[@synthetic0\]$/ }).waitFor();
      await search.press("Enter");
      await page.getByRole("list", { name: "Copy warnings" }).waitFor();
      // Copy consumes the old selection; choose two references while its warnings remain.
      await search.press("Shift+Enter");
      await search.press("ArrowDown");
      await search.press("Shift+Enter");
      await waitForCheck("large-notice-two-selected", () => document.querySelectorAll(".citation-token").length === 2);
      assert.deepEqual(page.viewportSize(), { width: 720, height: 480 }, "large-notice fixture uses the reported frame");
      assert.equal(await page.locator(".ui-notice-line").evaluate((node) => node.scrollHeight <= node.clientHeight + 1), true, "warnings keep to the one notice line");
      assert.equal(await page.evaluate(isWholeShelf), true, "the shelf stays outside the overflowing notice region");
      await search.evaluate((node) => { node.focus({ preventScroll: true }); node.setSelectionRange(2, 5); });
      const selection = () => search.evaluate((node) => ({ focused: document.activeElement === node, range: [node.selectionStart, node.selectionEnd],
        references: [...document.querySelectorAll('[role=option][data-citation-selected]')].map((row) => row.id) }));
      const chosen = await selection();
      const owners = () => page.evaluate(() => [document.querySelector("main"), ...document.querySelectorAll("main *")]
        .filter((node) => /auto|scroll/.test(getComputedStyle(node).overflowY) && node.clientHeight > 0 && node.scrollHeight > node.clientHeight + 1)
        .map((node) => node.className));
      await checkScan("large notice with selection");
      assert.deepEqual(await owners(), ["results-area scroll-area"], "a notice keeps to its line; the results keep their scroller");
      for (const height of [360, 480, 800, 480]) {
        await page.setViewportSize({ width, height });
        await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
        assert.deepEqual(await selection(), chosen, "layout changes preserve focus, query range and selected references");
        {
          await checkScan("resizing keeps the notice line and one scroller");
        }
      }
      for (const control of [page.getByRole("list", { name: "Copy warnings" }), page.getByRole("region", { name: "Preview" })]) {
        assert.equal(await reachable(control), true, "the notice line and the fixed preview remain reachable");
        await checkScan("revealing a notice keeps all three bands whole");
      }
      const editor = await openEditor();
      for (const control of [page.getByLabel("Page", { exact: true }), page.getByRole("button", { name: /^Show as / })]) {
        assert.equal(await reachable(control), true, "Page/Form remain reachable in the shared overlay");
      }
      await closeEditor(editor);
      await search.evaluate((node) => node.focus({ preventScroll: true }));
      assert.deepEqual(await selection(), chosen, "details preserve query range and selected references");
      await page.getByRole("button", { name: "Dismiss copy warnings" }).click();
      await page.getByRole("list", { name: "Copy warnings" }).waitFor({ state: "detached" });
      assert.deepEqual(await owners(), ["results-area scroll-area"], "empty notices restore the results scroller");
      assert.deepEqual((await selection()).references, chosen.references, "dismissing warnings keeps selected references");
      await checkScan("dismissed notice leaves one scroller");
      assert.deepEqual(resizes, [], "no native size requests from content");
      assert.deepEqual(errors, [], "no page errors");
      await page.close(); profiles += 1; continue;
    }
    if (small) {
      await page.locator(".shelf .shelf-citation").filter({ hasText: /^\[@synthetic0\]$/ }).waitFor();
      await waitForCheck("results-announced", () => document.querySelector('[aria-label="Search results"]').textContent.trim().length > 0);
      for (const nextHeight of [480, 360]) {
        await page.setViewportSize({ width, height: nextHeight });
        await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
        await checkScan("dragging preserves the bounded middle and whole search/footer");
      }
    }
    assert.equal(await reachable(page.getByRole("region", { name: "Preview" })), true, "preview is whole in its fixed band");
    let editor = await openEditor();
    for (const control of [page.getByLabel("Page", { exact: true }), page.getByRole("button", { name: /^Show as / })]) {
      assert.equal(await reachable(control), true, "Page/Form remain reachable in the shared overlay");
      await checkScan("details keep fixed bands and separate scroll areas");
    }
    await closeEditor(editor);
    await search.press("Shift+Enter");
    await page.getByRole("region", { name: "Preview" }).waitFor();
    await page.setViewportSize({ width: 720, height: Math.max(height, 480) });
    editor = await openEditor();
    await page.getByLabel("Page", { exact: true }).fill("12");
    await page.setViewportSize({ width: 480, height: 360 });
    await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    await checkScan("resizing while editing keeps fixed bands and separate scroll areas");
    await waitForCheck("drawer-between-results-and-footer", () => {
      const drawer = document.querySelector("main > .ui-drawer-slot > .ui-drawer");
      if (!drawer) return false;
      const bounds = drawer.getBoundingClientRect();
      const middle = document.querySelector("main > .picker-content").getBoundingClientRect();
      const footer = document.querySelector("main > footer").getBoundingClientRect();
      return bounds.width > 0 && bounds.height > 0 && bounds.left >= 0 && bounds.right <= innerWidth
        && bounds.top >= middle.bottom - 1 && bounds.bottom <= footer.top + 1;
    });
    const heading = editor.getByRole("heading", { level: 2 });
    assert.equal(await heading.evaluate((node) => {
      const title = node.getBoundingClientRect();
      return title.top >= 0 && title.bottom <= innerHeight && title.left >= 0 && title.right <= innerWidth;
    }), true, "the chosen reference stays readable in its editor at minimum size");
    assert.equal(await reachable(page.getByLabel("Page", { exact: true })), true, "the editor remains reachable");
    assert.equal(await page.getByLabel("Page", { exact: true }).evaluate((node) => document.activeElement === node), true, "resizing preserves Page focus");
    assert.equal(await page.getByLabel("Page", { exact: true }).inputValue(), "12", "folding preserves the person's edit");
    await closeEditor(editor);
    await page.setViewportSize({ width, height });
    await checkScan("shelf");
    await search.fill("refuse");
    await page.getByRole("alert").and(page.getByText(noticeText.failedSearch, { exact: true })).first().waitFor();
    await checkScan("failed search retains footer and one scroller");
    // Consumer oracle must reject a genuinely clipped frame, not only read CSS.
    await page.evaluate(() => { document.querySelector("main").style.height = "1px"; });
    assert.ok((await scan()).includes("footer action clipped"), `${caseLabel}: same geometry oracle detects clipped footer`);
    assert.deepEqual(resizes, [], "no native size requests from content");
    assert.deepEqual(errors, [], "no page errors");
    await page.close(); profiles += 1;
  }
  console.log(frameOnly
    ? `Picker frame: ${profiles} browser profiles passed (default/minimum, normal/Larger, light/dark, startup notices and editing).`
    : `Picker layout: ${profiles} browser profiles passed (default/minimum, normal/Larger/200%, light/dark, setup/loading/recovery, notices and editing).`);
} finally { await browser.close(); }
