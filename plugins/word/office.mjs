// SPDX-License-Identifier: MIT
// The document side of the Word add-in, through Office.js (WordApi 1.5): the
// same Zotero fields and document properties `mac.mjs` writes through Apple
// Events, so one document refreshes in either, and in Zotero. `client.mjs`
// decides what to write; this reads and writes it.
//
// A field is `b<n>` (the nth field of the main text) or `n<note>.<n>` (the nth
// field of a footnote), counted from 1 as Word counts them.
import { editText, joinPrefs, PREF, prefPieces } from "./client.mjs";

const HANGING = 36;

function isZotero(field) {
  return field.code.includes("ZOTERO_");
}

/** Every field with its Word object, in document order; a note's at its reference. */
async function locate(context) {
  const { body, properties } = context.document;
  const props = properties.customProperties;
  props.load("items/key,items/value");
  const fields = body.fields;
  fields.load("items/code");
  const notes = body.footnotes;
  notes.load("items");
  await context.sync();
  const noteFields = notes.items.map((note) => {
    const inNote = note.body.fields;
    inNote.load("items/code");
    return inNote;
  });
  const results = [];
  const texts = (field) => {
    const range = field.result;
    range.load("text");
    results.push(range);
    return range;
  };
  // How many note references come before each field of the main text.
  const before = fields.items.map((field) => notes.items.map((note) => note.reference.compareLocationWith(field.result)));
  await context.sync();
  const found = [];
  fields.items.forEach((field, index) => {
    const at = before[index].filter((place) => place.value === "Before" || place.value === "AdjacentBefore").length;
    found.push({ id: `b${index + 1}`, key: [at, 0, index], note: 0, field, result: texts(field) });
  });
  noteFields.forEach((inNote, note) => {
    inNote.items.forEach((field, index) => {
      found.push({ id: `n${note + 1}.${index + 1}`, key: [note, 1, index], note: note + 1, field, result: texts(field) });
    });
  });
  await context.sync();
  found.sort((a, b) => a.key[0] - b.key[0] || a.key[1] - b.key[1] || a.key[2] - b.key[2]);
  return {
    prefs: joinPrefs(props.items.map((item) => [item.key, item.value])),
    properties: props,
    fields: found.filter(({ field }) => isZotero(field)),
  };
}

/** The document's Zotero fields and preferences, as `client.mjs` reads them. */
export async function read(context) {
  const found = await locate(context);
  return {
    prefs: found.prefs,
    fields: found.fields.map(({ id, field, note, result }) => ({ id, code: field.code, text: result.text, note })),
  };
}

function style(range, run) {
  range.font.set({
    italic: Boolean(run.italic),
    bold: Boolean(run.bold),
    smallCaps: Boolean(run.small_caps),
    underline: run.underline ? "Single" : "None",
    superscript: run.script === "superscript",
    subscript: run.script === "subscript",
  });
}

/** Replace a field's visible text with the edit's styled runs. */
function write(field, edit) {
  let last = null;
  edit.paragraphs.forEach((runs, paragraph) => {
    runs.forEach((run, index) => {
      const text = (paragraph && !index ? "\n" : "") + run.text;
      last = last ? last.insertText(text, "After") : field.result.insertText(text, "Replace");
      style(last, run);
    });
  });
  if (!last) field.result.insertText(editText(edit), "Replace");
  if (edit.hanging_indent) {
    const paragraphs = field.result.paragraphs;
    paragraphs.load("items");
    return paragraphs;
  }
  return null;
}

/** Store the answer, writing each edit only into a field that still has the code it was read with. */
export async function apply(context, snapshot, answer) {
  const found = await locate(context);
  if (answer.prefs !== snapshot.prefs) {
    for (const item of found.properties.items) if (item.key.startsWith(PREF)) item.delete();
    for (const [key, value] of prefPieces(answer.prefs)) found.properties.add(key, value);
  }
  const byId = new Map(found.fields.map((entry) => [entry.id, entry]));
  const changed = [];
  const indents = [];
  for (const edit of answer.edits) {
    const entry = byId.get(edit.id);
    if (!entry || entry.field.code !== edit.expect) {
      changed.push(edit.id);
      continue;
    }
    entry.field.code = edit.code;
    const paragraphs = write(entry.field, edit);
    if (paragraphs) indents.push(paragraphs);
  }
  await context.sync();
  for (const paragraphs of indents) {
    for (const paragraph of paragraphs.items) {
      paragraph.leftIndent = HANGING;
      paragraph.firstLineIndent = -HANGING;
    }
  }
  await context.sync();
  return { written: answer.edits.length - changed.length, changed, kept: answer.kept };
}

/** Put an empty Zotero field at the selection, in a new footnote for a note style. */
export async function placeholder(context, code, footnote) {
  const selection = context.document.getSelection();
  const field = footnote
    ? selection.insertFootnote("").body.getRange("Start").insertField("Start", "Addin")
    : selection.insertField("Replace", "Addin");
  field.code = code;
  await context.sync();
  const made = (await locate(context)).fields.filter((entry) => entry.field.code === code);
  if (made.length !== 1) throw new Error("Word did not keep the new field.");
  return made[0].id;
}

/** Take away a placeholder, and the footnote made for it. */
export async function remove(context, id) {
  const entry = (await locate(context)).fields.find((found) => found.id === id);
  if (!entry) return;
  const note = /^n(\d+)\./.exec(id);
  if (note) {
    const notes = context.document.body.footnotes;
    notes.load("items");
    await context.sync();
    notes.items[Number(note[1]) - 1].delete();
  } else {
    entry.field.delete();
  }
  await context.sync();
}

/** The document side for `client.mjs`, inside one `Word.run`. */
export function document(context) {
  return {
    read: () => read(context),
    apply: (snapshot, answer) => apply(context, snapshot, answer),
    placeholder: (code, footnote) => placeholder(context, code, footnote),
    remove: (id) => remove(context, id),
  };
}
