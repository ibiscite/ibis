// SPDX-License-Identifier: MIT
// The document side of the Word add-in, through Office.js (WordApi 1.5): the
// same Zotero fields and document properties `mac.mjs` writes through Apple
// Events, so one document refreshes in either, and in Zotero. `client.mjs`
// decides what to write; this reads and writes it.
//
// A field is `b<n>` (the nth field of the main text), `n<note>.<n>` (in a
// footnote) or `e<note>.<n>` (in an endnote), counted from 1 as Word counts.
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
  const kinds = [["n", body.footnotes], ["e", body.endnotes]];
  for (const [, notes] of kinds) notes.load("items");
  await context.sync();
  const notes = kinds.flatMap(([kind, list]) => list.items.map((note, index) => {
    const inNote = note.body.fields;
    inNote.load("items/code");
    return { kind, index, note, fields: inNote };
  }));
  const texts = (field) => {
    const range = field.result;
    range.load("text");
    return range;
  };
  // Where each field of the main text and each note reference sits: by how
  // many note references come before it.
  const earlier = (range) => notes.map(({ note }) => note.reference.compareLocationWith(range));
  const before = fields.items.map((field) => earlier(field.result));
  const noteBefore = notes.map(({ note }) => earlier(note.reference));
  await context.sync();
  const count = (places) => places.filter((place) => place.value === "Before" || place.value === "AdjacentBefore").length;
  const found = [];
  fields.items.forEach((field, index) => {
    found.push({ id: `b${index + 1}`, key: [count(before[index]), 0, index], note: 0, field, result: texts(field) });
  });
  notes.forEach(({ kind, index: note, fields: inNote }, at) => {
    inNote.items.forEach((field, index) => {
      found.push({ id: `${kind}${note + 1}.${index + 1}`, key: [count(noteBefore[at]), 1, index], note: note + 1, field, result: texts(field) });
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

// Each run sets only what it needs: small capitals need WordApiDesktop 1.3,
// which Word on the web lacks, so a plain run must not touch them.
function style(range, run) {
  const font = { italic: Boolean(run.italic), bold: Boolean(run.bold) };
  if (run.underline) font.underline = "Single";
  if (run.script === "superscript") font.superscript = true;
  if (run.script === "subscript") font.subscript = true;
  if (run.small_caps) font.smallCaps = true;
  range.font.set(font);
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
  const texts = new Map(snapshot.fields.map((field) => [field.id, field.text]));
  const changed = [];
  const indents = [];
  for (const edit of answer.edits) {
    const entry = byId.get(edit.id);
    if (!entry || entry.field.code !== edit.expect || entry.result.text !== texts.get(edit.id)) {
      changed.push(edit.id);
      continue;
    }
    entry.field.code = edit.code;
    if (edit.code_only) continue;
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

/**
 * Put an empty Zotero field at the end of the selection, never over it, in
 * a new footnote for a note style. Returns the field's id and the Word
 * objects made, which `remove` takes away by identity, not by number.
 */
export async function placeholder(context, code, footnote) {
  const selection = context.document.getSelection();
  const note = footnote ? selection.insertFootnote("") : null;
  const field = note ? note.body.getRange("Start").insertField("Start", "Addin") : selection.insertField("End", "Addin");
  field.code = code;
  await context.sync();
  const found = (await locate(context)).fields.filter((entry) => entry.field.code === code && entry.id.startsWith(note ? "n" : "b"));
  const places = found.map((entry) => entry.result.compareLocationWith(field.result));
  await context.sync();
  const at = places.findIndex((place) => place.value === "Equal");
  if (at < 0) throw new Error("Word did not keep the new field.");
  return { id: found[at].id, made: { field, note, code } };
}

/** Take away a placeholder Ibis made, and its footnote, if it still holds only the empty field. */
export async function remove(context, made) {
  made.field.load("code");
  made.field.result.load("text");
  made.note?.body.load("text");
  await context.sync();
  if (made.field.code !== made.code) return;
  const alone = made.note && made.note.body.text.trim() === made.field.result.text.trim();
  (alone ? made.note : made.field).delete();
  await context.sync();
}

/** The document side for `client.mjs`, inside one `Word.run`. */
export function document(context) {
  const placed = new Map();
  return {
    read: () => read(context),
    apply: (snapshot, answer) => apply(context, snapshot, answer),
    async placeholder(code, footnote) {
      const { id, made } = await placeholder(context, code, footnote);
      placed.set(id, made);
      return id;
    },
    remove: (id) => (placed.has(id) ? remove(context, placed.get(id)) : undefined),
  };
}
