// SPDX-License-Identifier: MIT
// What every Word client does, whatever drives Word: read the document's
// Zotero fields, ask Ibis's `fields` method what to write, and write it. A
// client supplies the document side (`doc`) and the way to reach Ibis (`ibis`);
// both may answer with promises.

export const PLACEHOLDER = " ADDIN ZOTERO_ITEM CSL_CITATION {} ";
export const BIBLIOGRAPHY = ' ADDIN ZOTERO_BIBL {"uncited":[],"omitted":[],"custom":[]} CSL_BIBLIOGRAPHY ';
export const PREF = "ZOTERO_PREF_";
export const PREF_PIECE = 255;

/** Preferences stored in pieces, as Zotero stores them: `[[name, value], …]`. */
export function prefPieces(prefs) {
  const pieces = [];
  for (let at = 0; at < prefs.length; at += PREF_PIECE) {
    pieces.push([`${PREF}${pieces.length + 1}`, prefs.slice(at, at + PREF_PIECE)]);
  }
  return pieces;
}

/** The preferences read back from `[[name, value], …]` document properties. */
export function joinPrefs(properties) {
  const pieces = properties
    .filter(([name]) => name.startsWith(PREF))
    .map(([name, value]) => [Number(name.slice(PREF.length)), value])
    .sort((a, b) => a[0] - b[0]);
  return pieces.map(([, value]) => value).join("") || null;
}

/** A field's runs as one text, paragraphs ending with `\r` as in Word. */
export function editText(edit) {
  return edit.paragraphs.map((runs) => runs.map((run) => run.text).join("")).join("\r");
}

function cite(values) {
  if (values.item) return [{ item: { by: "id", value: values.item }, locator: page(values.page) }];
  if (!values.key) throw new Error("name the reference with --key");
  return [{
    item: { by: "key", value: values.key },
    ...(values.page ? { locator: { term: "page", value: values.page } } : {}),
  }];
}

function page(value) {
  return value?.trim() ? { term: "page", value: value.trim() } : null;
}

/** The citation list and the identities the pane may edit. */
export async function citations(doc) {
  const { fields } = await doc.read();
  return fields.filter(({ code }) => code.trimStart().startsWith("ADDIN ZOTERO_ITEM CSL_CITATION "))
    .map((field) => {
      let items = [];
      try {
        const data = JSON.parse(field.code.slice(field.code.indexOf(" CSL_CITATION ") + " CSL_CITATION ".length));
        items = (data.citationItems ?? []).map((item) => ({
          title: item.itemData?.title,
          locator: item.locator ?? "",
          label: item.label ?? "page",
        }));
      } catch {
        // A damaged field can still be shown by its visible text.
      }
      return { ...field, items };
    });
}

function request(snapshot, style, set = {}) {
  return {
    app: "word",
    prefs: snapshot.prefs,
    ...(style ? { style } : {}),
    fields: snapshot.fields.map(({ id, code, text, note }) => ({ id, code, text, note, ...(set[id] ? { set: set[id] } : {}) })),
  };
}

async function ask(ibis, params) {
  const result = await ibis(params);
  // The reason is one of Ibis's fixed codes; the rest can quote the document.
  if (result.outcome !== "refreshed") throw new Error(`Ibis refused: ${String(result.reason ?? "unknown").replace(/[^a-z-]/g, "")}`);
  return result;
}

/** Whether the document still holds what `snapshot` read: every field, in order, and the preferences. */
function unchanged(now, snapshot) {
  const shape = ({ prefs, fields }) => JSON.stringify([prefs, fields.map(({ id, code, text, note }) => [id, code, text, note])]);
  return shape(now) === shape(snapshot);
}

// An answer covers the whole document as read, so it is written only into
// that document: a change anywhere meanwhile leaves everything as it is.
async function store(doc, snapshot, answer) {
  if (!unchanged(await doc.read(), snapshot)) throw new Error("The document changed while Ibis worked; nothing was written. Run it again.");
  return doc.apply(snapshot, answer);
}

/**
 * Run one command: `refresh`, `insert` (a citation at the selection, in a new
 * footnote for a note style), `bibliography` (at the selection) or `edit`
 * (`values.field`'s citation). `values` holds `style`, `key`, `page` and `field`.
 */
export async function run(command, values, doc, ibis) {
  let snapshot = await doc.read();
  let set = {};
  const style = values.defaultStyle && snapshot.prefs ? undefined : values.style;
  if (values.original && !snapshot.fields.some((field) =>
    field.id === values.original.id && field.code === values.original.code && field.text === values.original.text
  )) {
    throw new Error("The selected citation changed. Read the citations again.");
  }
  if (command === "insert" || command === "bibliography") {
    // Ask for nothing Ibis would refuse before touching the document.
    const cites = command === "insert" ? cite(values) : null;
    const notes = command === "insert" && (await ask(ibis, request(snapshot, style))).notes;
    const id = await doc.placeholder(command === "insert" ? PLACEHOLDER : BIBLIOGRAPHY, notes);
    snapshot = await doc.read();
    set = { [id]: cites ? { citation: cites } : "bibliography" };
    try {
      return await store(doc, snapshot, await ask(ibis, request(snapshot, style, set)));
    } catch (failure) {
      // Leave no empty field behind, nor a footnote made to hold it; a
      // client removes only its own placeholder, still empty.
      try {
        await doc.remove(id);
      } catch {
        failure.message += " Its empty field may still be in the document.";
      }
      throw failure;
    }
  }
  if (command === "edit") {
    set = { [values.field]: { citation: cite(values) } };
  } else if (command === "revise") {
    set = { [values.field]: { revise: {
      index: values.index,
      item: values.item ? { by: "id", value: values.item } : null,
      locator: values.keepLocator ?? page(values.page),
    } } };
  } else if (command === "fix") {
    set = { [values.field]: "fix" };
  } else if (command !== "refresh") {
    throw new Error(`unknown command: ${command}`);
  }
  return store(doc, snapshot, await ask(ibis, request(snapshot, style, set)));
}

/** Read typed clues before asking the engine. The Word revision stays in the pane. */
export async function findClues(doc, lookup) {
  const scan = await doc.clues();
  const matches = [];
  // Keep each request within the method's clue-count limit.
  for (let at = 0; at < scan.clues.length; at += 100) {
    const batch = scan.clues.slice(at, at + 100);
    matches.push(...(await lookup({ clues: batch.map((clue) => clue.query) })).clues);
  }
  return { scan, matches };
}

/** Format every selected clue before queuing any edits in Word. */
export async function citeClues(doc, scan, selected, ibis, newStyle) {
  const snapshot = await doc.read();
  const style = snapshot.prefs ? undefined : newStyle;
  const { notes } = await ask(ibis, request({ prefs: snapshot.prefs, fields: [] }, style));
  return doc.replaceClues(scan, selected, notes, (ordered) => {
    if (!unchanged(snapshot, { prefs: ordered.prefs, fields: ordered.original })) {
      throw new Error("The document changed. Find Clues again.");
    }
    return ask(ibis, request(ordered, style, Object.fromEntries(
      selected.map(({ index, references }) => [`clue-${index}`, { citation: references }]),
    )));
  });
}
