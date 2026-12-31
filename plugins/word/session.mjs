// SPDX-License-Identifier: MIT
export async function excelSelection(office, nowhere, bibliography, excel = globalThis.Excel) {
  if (!excel || !office.context.requirements.isSetSupported("ExcelApi", "1.16")) throw new Error(nowhere);
  const run = (work) => excel.run(work).catch(error => {
    if (!error?.code) throw error;
    throw new Error(nowhere, { cause: error });
  });
  async function selection(context) {
    const cell = context.workbook.getSelectedRange();
    const sheet = cell.worksheet;
    cell.load("address,rowCount,columnCount");
    sheet.load("id");
    await context.sync();
    if (cell.rowCount !== 1 || cell.columnCount !== 1) throw new Error(nowhere);
    return { cell, address: cell.address, sheet: sheet.id };
  }
  async function contents(context, range) {
    range.load("valuesAsJson,hasSpill");
    const formulas = range.getSpecialCellsOrNullObject("Formulas");
    const merged = range.getMergedAreasOrNullObject();
    await context.sync();
    if (!merged.isNullObject || range.hasSpill !== false) throw new Error(nowhere);
    if (!formulas.isNullObject) {
      // Only a formula inside the actual destination can block the write.
      const overlap = formulas.getIntersectionOrNullObject(range);
      await context.sync();
      if (!overlap.isNullObject) throw new Error(nowhere);
    }
    const values = range.valuesAsJson.map(([cell]) => cell);
    if (values.some(cell => cell.type !== "Empty" && (bibliography || cell.type !== "String"
      || typeof cell.basicValue !== "string" || cell.properties || cell.referencedValues))) throw new Error(nowhere);
    return values[0].type === "Empty" ? "" : values[0].basicValue;
  }
  const original = await run(async context => {
    const { cell, address, sheet } = await selection(context);
    return { address, sheet, keep: await contents(context, cell) };
  });
  return {
    before: original.keep,
    keep: original.keep,
    write: (lines, beginWrite) => run(async context => {
      const { cell, address, sheet } = await selection(context);
      if (address !== original.address || sheet !== original.sheet || !lines.length) throw new Error(nowhere);
      const range = lines.length === 1 ? cell : cell.getResizedRange(lines.length - 1, 0);
      if (await contents(context, range) !== original.keep) throw new Error(nowhere);
      beginWrite?.();
      range.valuesAsJson = lines.map(basicValue => [{ type: "String", basicValue }]);
      await context.sync();
    }),
  };
}

export function zoomPage(preview, picture, event, devicePixelRatio) {
  // Keep the spot that was clicked in view.
  const { left, top, width, height } = picture.getBoundingClientRect();
  const across = (event.clientX - left) / width;
  const down = (event.clientY - top) / height;
  const zoomed = preview.classList.toggle("zoomed");
  // Zoomed, each image pixel takes one screen pixel.
  picture.style.inlineSize = zoomed ? `${picture.naturalWidth / Math.max(1, devicePixelRatio)}px` : "";
  if (!zoomed) return;
  preview.scrollLeft = across * picture.scrollWidth - preview.clientWidth / 2;
  preview.scrollTop = down * picture.scrollHeight - preview.clientHeight / 2;
}

// Ibis answers only the pane whose address its own manifest gave.
const paneKey = () => new URLSearchParams(globalThis.location?.search).get("key") ?? "";

export function paneRequest(server, method, params, signal) {
  return fetch("/rpc", {
    signal, method: "POST", mode: "same-origin", redirect: "error",
    headers: { "content-type": "application/json", "x-ibis-server": server, "x-ibis-pane": paneKey() },
    body: JSON.stringify({ method, params }),
  });
}

// Ignore a second command while the editor is answering. A passive read
// that started before a command must not redraw the pane after it.
export function paneCommands(tell, failed) {
  let busy = false, revision = 0;
  return {
    get busy() { return busy; },
    get revision() { return revision; },
    async run(target, work) {
      if (busy) return;
      busy = true;
      revision++;
      target.setAttribute("aria-busy", "true");
      try { tell(""); await work(); }
      catch (error) { failed(error); }
      finally { target.removeAttribute("aria-busy"); busy = false; }
    },
  };
}

export async function reviewCitations(app, { prefs, citations, list }, rpc) {
  if (!citations.length && !list) return { prefs, fields: [] };
  const sent = [...citations, ...(list ? [list] : [])].map(({ id, code, text, held }) => ({ id, code, text, ...(held ? { held } : {}) }));
  const { fields, ...settings } = await rpc("field-review", { app, prefs, fields: sent });
  return { ...settings, fields, list: list ? fields.pop() : null };
}

// WebKit needs the write in the click itself. Supply its contents later,
// after the engine has authorized the row or formatted the export.
export async function copyText(text, denied) {
  try {
    const type = "text/plain";
    await navigator.clipboard.write([new ClipboardItem({ [type]: text.then(value => new Blob([value], { type })) })]);
  } catch (cause) {
    await text;
    throw new Error(denied, { cause });
  }
}

// A scan after the write cannot change whether the write succeeded.
export async function afterRepair(message, rescan, failed) {
  try {
    await rescan();
    return message;
  } catch (error) {
    if (error?.word === "actionTracking") throw error;
    return [message, failed].filter(Boolean).join(" ");
  }
}

/** The grant carries share-safe records for local document formatting. */
export function citationValues(word) {
  return { style: word.style, resolvedReferences: word.references };
}
