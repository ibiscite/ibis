// SPDX-License-Identifier: MIT
import assert from "node:assert/strict";
import { test } from "node:test";
import { zoomPage, excelSelection, stageReference } from "./session.mjs";
import { read } from "./mac.mjs";
import { styledRuns, textDocument } from "./office.mjs";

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
        put.push(value);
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
  assert.deepEqual(put, [cell + " Vale"]);
});

test("Add applies the typed details to the search that finished ahead of it", async () => {
  const target = { index: 0, item: "Fen" };
  const details = { prefix: "see", suffix: "here", locator: { term: "page", value: "6" } };
  const actions = [];
  const library = {
    seen: () => null,
    state: () => ({ highlight: "Vale" }),
    showQuery() {},
    async act(action) {
      actions.push(action);
      return { screen: { actions: [{ id: "page", edit_target: target }] }, citation: [
        { edit_target: { index: 1, item: "Vale" }, details: { prefix: "other", form: "narrative" } },
        { edit_target: target, details: {} },
      ] };
    },
  };
  await stageReference(library, details, () => actions.push("clear"));
  assert.deepEqual(actions, [{ intent: "add" }, { intent: "details", target, details }, "clear"]);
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

test("a run border does not make moved text bold", () => {
  const xml = '<w:body><w:r><w:rPr><w:bdr w:val="single"/></w:rPr><w:t>Vale</w:t></w:r></w:body>';
  assert.equal(styledRuns(xml)[0].bold, false);
});

test("the Mac reader keeps Word hyphens in field codes and results", () => {
  const code = " ADDIN ZOTERO_ITEM CSL_CITATION {\"title\":\"A\u001eB\"} ";
  const text = "Vale\u001fFen\u001eMay";
  const snapshot = read((script, [column, record]) =>
    ["F", "b1", "7", "0", code, text].join(column) + record);
  assert.deepEqual(snapshot.fields, [{ id: "b1", note: 0, code, text }]);
});
