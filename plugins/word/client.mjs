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
  if (!values.key) throw new Error("name the reference with --key");
  return [{
    item: { by: "key", value: values.key },
    ...(values.page ? { locator: { term: "page", value: values.page } } : {}),
  }];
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
  if (result.outcome !== "refreshed") throw new Error(`Ibis refused: ${JSON.stringify(result)}`);
  return result;
}

/**
 * Run one command: `refresh`, `insert` (a citation at the selection, in a new
 * footnote for a note style), `bibliography` (at the selection) or `edit`
 * (`values.field`'s citation). `values` holds `style`, `key`, `page` and `field`.
 */
export async function run(command, values, doc, ibis) {
  let snapshot = await doc.read();
  let set = {};
  if (command === "insert" || command === "bibliography") {
    // Ask for nothing Ibis would refuse before touching the document.
    const cites = command === "insert" ? cite(values) : null;
    const notes = command === "insert" && (await ask(ibis, request(snapshot, values.style))).notes;
    const id = await doc.placeholder(command === "insert" ? PLACEHOLDER : BIBLIOGRAPHY, notes);
    snapshot = await doc.read();
    set = { [id]: cites ? { citation: cites } : "bibliography" };
    let answer;
    try {
      answer = await ask(ibis, request(snapshot, values.style, set));
    } catch (failure) {
      // Leave no empty field behind, nor a footnote made to hold it.
      await doc.remove(id);
      throw failure;
    }
    return doc.apply(snapshot, answer);
  }
  if (command === "edit") {
    set = { [values.field]: { citation: cite(values) } };
  } else if (command !== "refresh") {
    throw new Error(`unknown command: ${command}`);
  }
  return doc.apply(snapshot, await ask(ibis, request(snapshot, values.style, set)));
}
