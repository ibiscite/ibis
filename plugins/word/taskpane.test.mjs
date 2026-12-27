// SPDX-License-Identifier: MIT
import assert from "node:assert/strict";
import { test } from "node:test";
import { afterRepair, zoomPage, excelSelection, stageReference } from "./session.mjs";
import { read } from "./mac.mjs";
import { textDocument } from "./office.mjs";

test("repair success survives a failed rescan", async () => {
  const report = await afterRepair("2 repaired.", async () => { throw new Error("offline"); }, "Scan again.");
  assert.equal(report, "2 repaired. Scan again.");
});

test("the rescan never hides a Track Changes warning", async () => {
  const warning = Object.assign(new Error("Check Track Changes"), { word: "actionTracking" });
  await assert.rejects(afterRepair("2 repaired.", async () => { throw warning; }, "Scan again."), warning);
});

function spreadsheet() {
  let ledger;
  const put = [];
  const office = {
    AsyncResultStatus: { Succeeded: "succeeded" },
    CoercionType: { Matrix: "matrix", Text: "text" },
    ValueFormat: { Formatted: "formatted" },
    context: { document: {
      settings: {
        get: () => ledger,
        set: (_, value) => { ledger = value; },
        saveAsync: (done) => done({ status: "succeeded" }),
      },
      setSelectedDataAsync(value, options, done) {
        put.push([value, options.coercionType]);
        done({ status: "succeeded" });
      },
    } },
  };
  return { office, put };
}

test("Excel joins a multiline cell and stops on a failed selection read", async () => {
  const { office, put } = spreadsheet();
  const nowhere = "Choose a cell";
  const doc = textDocument(office, { rows: true, nowhere, around: () => excelSelection(office, nowhere) });
  const cell = "Charted\nin\tMay";
  office.context.document.getSelectedDataAsync = (type, options, done) =>
    done({ status: "succeeded", value: type === "matrix" && options.valueFormat === "formatted" ? [[cell]] : cell });
  await doc.type("Vale");
  office.context.document.getSelectedDataAsync = (type, options, done) => done({ status: "failed" });
  await assert.rejects(doc.type("Fen"), /Choose a cell/);
  // As text, Excel would split it at the line break and the tab into the cells beside it.
  assert.deepEqual(put, [[[[cell + " Vale"]], "matrix"]]);
});

// Vale is cited already; the answers to what was typed or pressed come with settle().
function staging({ shown, settled, taken = settled, page = null }) {
  const target = (index, item) => ({ index, item });
  const state = (last) => ({ screen: { actions: [{ id: "page", edit_target: last }] }, citation: [
    { added: true, row: { id: "Vale" }, edit_target: target(1, "Vale"),
      details: { prefix: "other", form: "narrative", locator: page && { term: "page", value: page } } },
    { added: true, row: { id: "Fen" }, edit_target: target(0, "Fen"), details: {} },
  ] });
  const actions = [];
  let highlight = shown;
  return {
    actions,
    target,
    library: {
      seen: () => highlight,
      state: () => state(target(1, "Vale")),
      settle: async () => { highlight = settled; },
      showQuery() {},
      async act(action) {
        actions.push(action);
        return state(taken ? target(taken === "Vale" ? 1 : 0, taken) : target(1, "Vale"));
      },
    },
  };
}
const details = { prefix: "see", suffix: "here", locator: { term: "page", value: "6" } };

test("typed details follow the search or the move that finished ahead of Add", async () => {
  for (const shown of [null, "Vale"]) {
    const { library, actions, target } = staging({ shown, settled: "Fen" });
    assert.ok(await stageReference(library, details, () => actions.push("clear")));
    assert.deepEqual(actions, [{ intent: "add" }, { intent: "details", target: target(0, "Fen"), details }, "clear"]);
  }
});

test("typed details never reach a reference that was cited before", async () => {
  const none = staging({ shown: null, settled: null });
  assert.equal(await stageReference(none.library, details, () => none.actions.push("clear")), null);
  assert.deepEqual(none.actions, []);
  // Add took nothing, and the citation answers with its last reference.
  const refused = staging({ shown: "Fen", settled: "Fen", taken: "Vale" });
  assert.equal(await stageReference(refused.library, details, () => refused.actions.push("clear")), null);
  assert.deepEqual(refused.actions, [{ intent: "add" }]);
});

test("the same work added again keeps its first page, and the pane says so", async () => {
  const { library, actions } = staging({ shown: "Vale", settled: "Vale", page: "12" });
  await assert.rejects(stageReference(library, { locator: details.locator }, () => actions.push("clear"), null, "Already in"), /Already in/);
  assert.deepEqual(actions, []);
  // Its missing suffix can still be filled in.
  assert.ok(await stageReference(library, { suffix: "here" }, () => actions.push("clear")));
  assert.equal(actions.at(-1), "clear");
});

test("a double-clicked row gets the typed details before its highlight is answered", async () => {
  const { library, actions } = staging({ shown: "Vale", settled: "Vale", taken: "Fen" });
  assert.ok(await stageReference(library, details, () => actions.push("clear"), "Fen"));
  assert.equal(actions.at(-1), "clear");
});

test("PDF zoom centers the point clicked on the small page", () => {
  let zoomed = false;
  const preview = { classList: { toggle: () => zoomed = !zoomed }, clientWidth: 200, clientHeight: 300 };
  const picture = {
    style: {}, naturalWidth: 800, scrollWidth: 800, scrollHeight: 1200,
    getBoundingClientRect: () => ({ left: 10, top: 20, width: zoomed ? 800 : 200, height: zoomed ? 1200 : 300 }),
  };
  zoomPage(preview, picture, { clientX: 160, clientY: 95 }, 1);
  assert.deepEqual([preview.scrollLeft, preview.scrollTop], [500, 150]);
});

test("a title containing ZOTERO_BIBL stays in the citation history", async () => {
  const { office } = spreadsheet();
  const doc = textDocument(office, { rows: true });
  const code = ' ADDIN ZOTERO_ITEM CSL_CITATION {"citationItems":[{"itemData":{"title":"ZOTERO_BIBL"}}]} ';
  const id = await doc.placeholder({ code });
  await doc.apply(await doc.read(), { edits: [{ id, code, paragraphs: [[{ text: "(Vale)" }]] }] });
  assert.deepEqual((await doc.read()).fields.map(field => field.code), [code]);
});

test("the Mac reader keeps Word hyphens in field codes and results", () => {
  const code = " ADDIN ZOTERO_ITEM CSL_CITATION {\"title\":\"A\u001eB\"} ";
  const text = "Vale\u001fFen\u001eMay";
  const snapshot = read((script, [column, record]) =>
    ["F", "b1", "7", "0", code, text].join(column) + record);
  assert.deepEqual(snapshot.fields, [{ id: "b1", note: 0, code, text }]);
});
