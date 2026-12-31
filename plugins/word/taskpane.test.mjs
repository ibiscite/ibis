// SPDX-License-Identifier: MIT
import assert from "node:assert/strict";
import { test } from "node:test";
import { afterRepair, zoomPage, excelSelection } from "./session.mjs";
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
  const sheet = {
    address: "Sheet1!A1", id: "sheet", rowCount: 1, columnCount: 1, cells: [], supported: true,
  };
  const range = (rows = 1) => ({
    address: sheet.address, rowCount: sheet.rowCount, columnCount: sheet.columnCount,
    worksheet: { id: sheet.id, load() {} },
    load() {},
    get valuesAsJson() { return Array.from({ length: rows }, (_, i) => [sheet.cells[i]?.value ?? { type: "Empty" }]); },
    set valuesAsJson(value) { put.push([this.address, value]); },
    get hasSpill() { return sheet.cells.slice(0, rows).some(cell => cell?.spill); },
    getSpecialCellsOrNullObject(kind) {
      assert.equal(kind, "Formulas");
      const overlap = sheet.cells.slice(0, rows).some(cell => cell?.formula);
      return {
        isNullObject: !(overlap || sheet.formulaOutsideSelection),
        getIntersectionOrNullObject: () => ({ isNullObject: !overlap }),
      };
    },
    getMergedAreasOrNullObject() { return { isNullObject: !sheet.cells.slice(0, rows).some(cell => cell?.merged) }; },
    getResizedRange(extraRows, extraColumns) {
      assert.equal(extraColumns, 0);
      return range(rows + extraRows);
    },
  });
  const excel = { run: (action) => action({ workbook: { getSelectedRange: () => range() }, async sync() {} }) };
  const office = {
    AsyncResultStatus: { Succeeded: "succeeded" },
    context: { requirements: { isSetSupported: () => sheet.supported }, document: {
      settings: {
        get: () => ledger,
        set: (_, value) => { ledger = value; },
        saveAsync: (done) => done({ status: "succeeded" }),
      },
    } },
  };
  const cell = (bibliography) => excelSelection(office, "Choose a cell", bibliography, excel);
  return { office, sheet, cell, put, doc: textDocument(office, { cell }) };
}

const stringCell = (basicValue) => ({ type: "String", basicValue });

test("Excel appends to one plain text cell and stores formula-like input as literal text", async () => {
  const { sheet, put, doc } = spreadsheet();
  sheet.formulaOutsideSelection = true;
  const value = "=Charted\nin\tMay";
  sheet.cells = [{ value: stringCell(value) }];
  await doc.type("Vale");
  sheet.cells = [];
  await doc.type("=1+1");
  assert.deepEqual(put, [
    ["Sheet1!A1", [[stringCell(value + " Vale")]]],
    ["Sheet1!A1", [[stringCell("=1+1")]]],
  ]);
});

test("Excel refuses formulas, nontext cells, merged cells, and selections of several cells", async () => {
  const { sheet, put, doc } = spreadsheet();
  const noWrite = () => assert.fail("rejected cell started a write");
  for (const current of [
    { formula: true, value: stringCell("") }, { merged: true }, { spill: true },
    { value: { type: "Double", basicValue: 12 } }, { value: { type: "Boolean", basicValue: false } },
  ]) {
    sheet.cells = [current];
    await assert.rejects(doc.type("Fen", noWrite), /Choose a cell/);
  }
  sheet.cells = [];
  for (const size of ["rowCount", "columnCount"]) {
    sheet[size] = 2;
    await assert.rejects(doc.type("Fen", noWrite), /Choose a cell/);
    sheet[size] = 1;
  }
  sheet.supported = false;
  await assert.rejects(doc.type("Fen", noWrite), /Choose a cell/);
  assert.deepEqual(put, []);
});

test("Excel refuses to write when the captured selection or its contents have changed", async () => {
  const { sheet, put, doc } = spreadsheet();
  const noWrite = () => assert.fail("changed cell started a write");
  for (const change of [
    { address: "Sheet1!A2" }, { id: "other-sheet" }, { cells: [{ value: stringCell("Changed") }] },
    { cells: [{ formula: true, value: stringCell("Kept") }] },
  ]) {
    Object.assign(sheet, { address: "Sheet1!A1", id: "sheet", cells: [{ value: stringCell("Kept") }] });
    await doc.capture(false);
    Object.assign(sheet, change);
    await assert.rejects(doc.type("Fen", noWrite), /Choose a cell/);
  }
  assert.deepEqual(put, []);
});

test("Excel checks every bibliography cell before writing", async () => {
  const { sheet, put, cell } = spreadsheet();
  const target = await cell(true);
  for (const occupied of [{ value: stringCell("Existing text") }, { formula: true, value: stringCell("") }]) {
    sheet.cells = [{}, occupied];
    await assert.rejects(target.write(["Vale", "Fen"], () => assert.fail("occupied range started a write")), /Choose a cell/);
  }
  assert.deepEqual(put, []);
  sheet.cells = [];
  await target.write(["Vale", "Fen"]);
  assert.deepEqual(put, [["Sheet1!A1", [[stringCell("Vale")], [stringCell("Fen")]]]]);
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
  const { doc } = spreadsheet();
  const code = ' ADDIN ZOTERO_ITEM CSL_CITATION {"citationItems":[{"itemData":{"title":"ZOTERO_BIBL"}}]} ';
  const id = await doc.project({ code });
  await doc.apply(await doc.read(), { edits: [{ id, code, paragraphs: [[{ text: "(Vale)" }]] }] });
  assert.deepEqual((await doc.read()).fields.map(field => field.code), [code]);
});
