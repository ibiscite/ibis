// SPDX-License-Identifier: MIT
// The document side of the Word add-in, through Office.js (WordApi 1.5): the
// same Zotero fields and document properties as the desktop commands.
// The engine decides what to write.
//
// A field is `b<n>` (the nth field of the main text), `n<note>.<n>` (in a
// footnote) or `e<note>.<n>` (in an endnote), counted from 1 as Word counts.
import { citationData, changedWords, checkUnchanged, editText, isBibliography, joinPrefs, PLACEHOLDER, PREF, prefPieces, run, scanStale, typedEdits, WordActionError } from "./client.mjs";

// Word for Windows gives a new Addin field no result, so text written into it
// lands after the field. A field from Open XML keeps an empty result to fill.
const PART = "http://schemas.openxmlformats.org";
const fieldXml = (properties) => [
  '<pkg:package xmlns:pkg="http://schemas.microsoft.com/office/2006/xmlPackage">',
  `<pkg:part pkg:name="/_rels/.rels" pkg:contentType="application/vnd.openxmlformats-package.relationships+xml">`,
  `<pkg:xmlData><Relationships xmlns="${PART}/package/2006/relationships">`,
  `<Relationship Id="rId1" Type="${PART}/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>`,
  "</Relationships></pkg:xmlData></pkg:part>",
  '<pkg:part pkg:name="/word/document.xml"',
  ' pkg:contentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml">',
  `<pkg:xmlData><w:document xmlns:w="${PART}/wordprocessingml/2006/main"><w:body><w:p>`,
  ...['<w:fldChar w:fldCharType="begin"/>', '<w:instrText xml:space="preserve"> ADDIN </w:instrText>',
    '<w:fldChar w:fldCharType="separate"/>', '<w:fldChar w:fldCharType="end"/>'].map((part) => `<w:r>${properties}${part}</w:r>`),
  "</w:p></w:body></w:document></pkg:xmlData></pkg:part></pkg:package>",
].join("");

/** A run's own font. Text typed after the field takes it on from the field's last run. */
function runProperties({ name, size, color } = {}) {
  const value = (text) => text.replace(/[&<>"]/g, (character) => `&#${character.charCodeAt(0)};`);
  const properties = [
    name && ["ascii", "hAnsi", "cs"].map((script) => `w:${script}="${value(name)}"`).join(" ").replace(/^/, "<w:rFonts ").concat("/>"),
    color && `<w:color w:val="${value(color.replace("#", ""))}"/>`,
    size && `<w:sz w:val="${Math.round(size * 2)}"/>`,
  ].filter(Boolean).join("");
  return properties && `<w:rPr>${properties}</w:rPr>`;
}

/**
 * The font of the text at each range where it is not its paragraph style's.
 * A citation takes it on; one in the style's own font is left to the style.
 * At a caret Word gives the font of what follows, so the text `before` it in
 * the paragraph counts first, unless its fonts are mixed.
 */
async function ownFonts(context, ranges, before = false, reload = []) {
  const read = "name,size,color";
  const places = ranges.map((range) => {
    const paragraph = range.paragraphs.getFirst();
    const fonts = [...(before ? [paragraph.getRange("Start").expandTo(range).font] : []), range.font];
    paragraph.load("style");
    for (const font of fonts) font.load(read);
    return { fonts, paragraph };
  });
  await context.sync();
  const styles = places.map(({ paragraph }) => {
    const style = context.document.getStyles().getByNameOrNullObject(paragraph.style);
    style.load("isNullObject");
    style.font.load(read);
    return style;
  });
  reloadFields(reload);
  await context.sync();
  return places.map(({ fonts }, at) => (styles[at].isNullObject ? {} : Object.fromEntries(read.split(",")
    .map((key) => [key, fonts.map((font) => font[key]).find(Boolean)])
    .filter(([key, value]) => value && value !== styles[at].font[key]))));
}

/** A new, empty Addin field at `where` in `range`, with this code. */
function newField(range, where, code, font) {
  return placeField(range, where, code, font).field;
}

/** A new field and the range it was put in, to put more after it. */
function placeField(range, where, code, font) {
  const placed = range.insertOoxml(fieldXml(runProperties(font)), where);
  const field = placed.fields.getFirst();
  field.code = code;
  // Word for Windows shows a new field's code until told otherwise.
  field.showCodes = false;
  return { placed, field };
}

function isZotero(field) {
  return /^\s*ADDIN ZOTERO_(?:ITEM CSL_CITATION |BIBL )/.test(field.code);
}

const precedes = (place) => place.value === "Before" || place.value === "AdjacentBefore";
const follows = (place) => place.value === "After" || place.value === "AdjacentAfter";
const order = (a, b) => a.key[0] - b.key[0] || a.key[1] - b.key[1] || a.key[2] - b.key[2] || a.key[3] - b.key[3];

function writePrefs(found, prefs) {
  for (const item of found.properties.items) if (item.key.startsWith(PREF)) item.delete();
  for (const [key, value] of prefPieces(prefs)) found.properties.add(key, value);
}

/**
 * While Track Changes is on, Word keeps a field's old text beside the new, and
 * a citation that moved beside itself. So what Ibis rewrites is not tracked, as
 * in Zotero, and tracking goes on again whatever happens. `track` turns it on
 * for what must stay a person's tracked insertion.
 */
async function untracked(context, mode, work) {
  let now = mode;
  const set = (wanted) => {
    if (wanted !== now) context.document.changeTrackingMode = wanted;
    now = wanted;
  };
  const doc = context.document;
  try {
    set("Off");
    work((on) => set(on ? (mode === "Off" ? "TrackAll" : mode) : "Off"));
    // Read back in the batch that restores tracking, before yielding to the user.
    set(mode);
    doc.load("changeTrackingMode");
    await context.sync();
    if (doc.changeTrackingMode === mode) return;
  } catch (error) {
    await restore();
    throw error;
  }
  await restore();

  async function restore() {
    for (let attempt = 0; attempt < 2; attempt++) {
      try {
        doc.changeTrackingMode = mode;
        doc.load("changeTrackingMode");
        await context.sync();
        if (doc.changeTrackingMode === mode) return;
      } catch { /* Word may accept a separate request after the failed batch. */ }
    }
    throw new WordActionError("actionTracking");
  }
}

// An empty string is meaningful. A failed read cannot authorize a write.
function reviewed({ value }) {
  if (typeof value !== "string") throw new WordActionError("actionAutomationFailed");
  return value;
}

async function missingFrom(context, version, ranges) {
  const texts = ranges.map((range) => range.getReviewedText(version));
  await context.sync();
  return texts.map((text, at) => !reviewed(text) && Boolean(ranges[at].text));
}

// Word lets only the main text have comments. Asking for them inside a note
// fails, and the whole batch with it.
const commentsOn = (range, inNote, items = "items") => (inNote ? { items: [] } : range.getComments().load(items));

const letters = (text) => text.replace(/[\s\p{C}]/gu, "");

/**
 * What Track Changes says of each citation: the person deleted it, or a part
 * of its text waits to be accepted or rejected. Ibis would write over that
 * part, so such a citation is held as it is. One only inserted whole is not.
 */
async function trackedParts(context, entries, reload) {
  const ranges = entries.map(({ result }) => result);
  // Queue the anchors with the revision reads. Never load comment text.
  const comments = entries.map(({ note, result }) => commentsOn(result, note, "items/id"));
  // Nor can a note have notes. Asked inside one, Word answers with that note itself.
  const objects = entries.map(({ note, result }) => [result.inlinePictures, ...(note ? [] : [result.footnotes, result.endnotes])]
    .map(list => list?.load("items")));
  const texts = ranges.map((range) => ["Current", "Original"].map((version) => range.getReviewedText(version)));
  // The first link in the range. Ibis writes none, so any is the person's.
  for (const range of ranges) range.load("hyperlink");
  reloadFields(reload);
  await context.sync();
  const parts = texts.map(([current, original], at) => [reviewed(current), reviewed(original), ranges[at].text]);
  return {
    deleted: parts.map(([current, , text]) => !current && Boolean(text)),
    inserted: parts.map(([, original, text]) => !original && Boolean(text)),
    cause: parts.map(([current, original, text], i) => {
      if (comments[i].items.length) return "comment";
      const [pictures, feet, ends] = objects[i];
      if (pictures?.items.length) return "picture";
      if (feet?.items.length || ends?.items.length) return "note";
      if (ranges[i].hyperlink) return "link";
      if (current && (original ? current !== original : letters(current) !== letters(text))) return "revision";
    }),
  };
}

/** Every field with its Word object, in document order; a note's at its reference. */
async function locate(context, selection, writing = false) {
  const { body, properties } = context.document;
  context.document.load("changeTrackingMode");
  const props = properties.customProperties;
  props.load("items/key,items/value");
  const fields = body.fields;
  fields.load("items/code");
  const kinds = [["n", body.footnotes], ["e", body.endnotes]];
  for (const [, notes] of kinds) notes.load("items");
  await context.sync();
  const notes = kinds.flatMap(([kind, list]) => list.items.map((note, index) => {
    const body = note.body;
    const inNote = body.fields;
    inNote.load("items/code");
    return { kind, index, note, body, fields: inNote };
  }));
  const texts = (field) => {
    const range = field.result;
    range.load("text");
    return range;
  };
  // Where each field of the main text and each note reference sits: by how
  // many note references come before it.
  const earlier = (range, references = notes) => references.map(({ note }) => note.reference.compareLocationWith(range));
  const before = fields.items.map((field) => earlier(field.result));
  // Each collection is in reference order. Only the other kind can interleave.
  const footnotes = notes.filter(({ kind }) => kind === "n");
  const endnotes = notes.slice(footnotes.length);
  const noteBefore = notes.map(({ note, kind }) => earlier(note.reference, kind === "n" ? endnotes : footnotes));
  if (notes.length) await context.sync();
  const count = (places) => places.filter(precedes).length;
  const locations = notes.map(({ index }, at) => index + count(noteBefore[at]));
  const found = [];
  fields.items.forEach((field, index) => {
    found.push({ id: `b${index + 1}`, story: body, key: [count(before[index]), 0, 2 * index + 1, 0], note: 0, field, result: texts(field) });
  });
  notes.forEach(({ kind, index: note, fields: inNote, body }, at) => {
    inNote.items.forEach((field, index) => {
      found.push({ id: `${kind}${note + 1}.${index + 1}`, story: body, key: [locations[at], 1, 2 * index + 1, 0], note: note + 1, field, result: texts(field) });
    });
  });
  // Compare the result, including in notes, without moving Word's selection.
  const places = selection && found.map(({ id, result }) => ({ id, place: result.compareLocationWith(selection) }));
  found.sort(order);
  // A citation the person deleted is gone, though Word still counts it.
  const cited = found.filter(({ field }) => isZotero(field));
  const { deleted, cause, inserted } = await trackedParts(context, cited, writing ? cited : []);
  const selected = places?.find(({ place }) => ["Contains", "ContainsStart", "ContainsEnd", "Equal"].includes(place.value))?.id ?? null;
  cited.forEach((entry, at) => { entry.cause = cause[at]; entry.held = Boolean(cause[at]); entry.inserted = inserted[at]; });
  return {
    caret: selected,
    tracking: context.document.changeTrackingMode ?? "Off",
    prefs: joinPrefs(props.items.map((item) => [item.key, item.value])),
    properties: props,
    fields: cited.filter((_, at) => !deleted[at]),
    all: found,
    body,
    notes: notes.map(({ kind, index, note, body }, at) => ({
      kind, number: index + 1, note, location: locations[at], body, reference: note.reference,
    })),
  };
}

/** The document's Zotero fields and preferences, as `client.mjs` reads them. */
export async function read(context) {
  const found = await locate(context);
  return { ...snapshot(found), tracked: found.tracking !== "Off" };
}

function snapshot(found) {
  return {
    prefs: found.prefs,
    fields: found.fields.map(({ id, field, note, result, held, cause, inserted }) => ({
      id, code: field.code, text: result.text, note, ...(held ? { held, cause } : {}), ...(inserted ? { inserted } : {}),
    })),
    notes: found.notes.length,
    others: otherManagers(found.all.map(({ field }) => field.code)),
  };
}

/** Field codes other reference managers write for a citation, by app. */
const OTHER_MANAGERS = [
  ["Mendeley", /^\s*ADDIN CSL_CITATION\b/],
  ["EndNote", /^\s*ADDIN EN\.CITE\b/],
  ["Citavi", /^\s*ADDIN CITAVI\.PLACEHOLDER\b/],
  ["Papers", /^\s*ADDIN PAPERS2_CITATIONS\b/],
];

/**
 * How many citations each other reference manager left in the document:
 * Ibis leaves them as they are, since only that app can update them.
 */
export function otherManagers(codes) {
  const counts = {};
  for (const code of codes) {
    const found = OTHER_MANAGERS.find(([, pattern]) => pattern.test(code));
    if (found) counts[found[0]] = (counts[found[0]] ?? 0) + 1;
  }
  return counts;
}

async function locateClues(context, writing = false) {
  const found = await locate(context);
  const stories = [{ body: found.body, number: 0 }, ...found.notes];
  const ranges = stories.map(({ body }) => {
    body.load("text");
    const options = { matchCase: false };
    const filled = body.search(String.raw`\[cite:[!\[\]^13^11]@\]`, { ...options, matchWildcards: true });
    const empty = body.search("[cite:]", options);
    filled.load("items/text");
    empty.load("items/text");
    return [filled, empty];
  });
  await context.sync();
  const probes = stories.flatMap((story, at) => {
    const [filled, empty] = ranges[at];
    const local = found.all.filter((entry) => entry.story === story.body);
    return [filled, empty].flatMap((group, groupIndex) => group.items.flatMap((range, index) => {
      const match = /^\[cite:([^\[\]\r\n\v]*)\]$/i.exec(range.text);
      if (!match) return [];
      return [{
        range, story, index, query: match[1].trim(),
        fields: local.map(({ result }) => result.compareLocationWith(range)),
        notes: story.number ? [] : found.notes.map(({ reference }) => reference.compareLocationWith(range)),
        // Merge the two searches at their position in the story.
        otherBefore: (groupIndex ? filled : empty).items.map((other) => other.compareLocationWith(range)),
      }];
    }));
  });
  if (writing) reloadFields(found.fields);
  await context.sync();
  const clues = probes.filter(outsideFields)
    .map(({ range, story, index, query, fields, notes, otherBefore }) => ({
      range, query, text: range.text, story,
      key: [
        story.number ? story.location : notes.filter(precedes).length,
        Number(Boolean(story.number)),
        2 * fields.filter(precedes).length,
        index + otherBefore.filter(precedes).length,
      ],
      footnotes: notes.filter((place, at) => precedes(place) && found.notes[at].kind === "n").length,
    })).sort(order);
  return { found, clues, revision: await revisionOf(stories.map(({ body }) => body.text), found, clues) };
}

const outsideFields = ({ fields }) => fields.every((place) => precedes(place) || follows(place));

// Word objects and document text stay in this adapter.
async function revisionOf(texts, found, clues, places) {
  const content = JSON.stringify([texts, snapshot(found), places, clues.map((clue) => clue && [clue.key, clue.text])]);
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(content));
  return Array.from(new Uint8Array(digest)).join(".");
}

// Word's search reads `^` as the start of a code.
const literal = (text) => text.replaceAll("^", "^^");

const ENTITIES = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };
const PLACEHOLDERS = { tab: "\t", noBreakHyphen: "\u001e", softHyphen: "\u001f", br: "\v" };

function textRuns(xml) {
  const body = xml.match(/<w:body\b[^>]*>([\s\S]*)<\/w:body>/)?.[1] ?? "";
  return [...body.matchAll(/<w:r(?:\s[^>]*)?>([\s\S]*?)<\/w:r>/g)].flatMap(([, run]) => {
    const look = run.match(/<w:rPr\b[^>]*>([\s\S]*?)<\/w:rPr>/)?.[1] ?? "";
    const text = [...run.replace(/<w:rPr\b[^>]*>[\s\S]*?<\/w:rPr>/, "")
      .matchAll(/<w:t(?:\s[^>]*)?>([^<]*)<\/w:t>|<w:(tab|noBreakHyphen|softHyphen|br)\b[^>]*>/g)]
      .map(([, words, mark]) => (mark ? PLACEHOLDERS[mark] : words.replace(/&(?:#(\d+)|#x([\da-f]+)|(\w+));/gi,
        (whole, decimal, hex, name) => (name ? ENTITIES[name] ?? whole : String.fromCodePoint(decimal ? Number(decimal) : parseInt(hex, 16))))))
      .join("");
    return text ? [{ text, look }] : [];
  });
}

// Direct formatting is lost even when every run has it. Deleted text
// may occupy no visible characters, so a revision makes offsets unsafe.
function localFormatting(xml, text) {
  if (/<w:(?:ins|del|delText|moveFrom|moveTo|rPrChange|pPrChange)\b/.test(xml)) return "revised";
  const paragraph = xml.match(/<w:pPr\b[^>]*>([\s\S]*?)<\/w:pPr>/)?.[1];
  if (paragraph && /<w:rPr\b[^>]*>[\s\S]*?<w:(?:b|i|bCs|iCs)\b/.test(paragraph)) return [{ start: 0, end: text.length }];
  const runs = textRuns(xml);
  if (runs.map((run) => run.text).join("") !== text) return null;
  let end = 0;
  return runs.flatMap(({ text, look }) => {
    const start = end;
    end += text.length;
    const direct = look.replace(/<w:(?:lang|noProof)\b[^>]*\/>/g, "").trim();
    if (!direct) return [];
    const italic = /^<w:i(?:\s+w:val="(?:true|1|on)")?\s*\/>(?:\s*<w:iCs\s*\/>)?$/.test(direct);
    return [{ start, end, italic }];
  });
}

/**
 * Where the main text has each citation that is only text, as the engine's
 * `typed-citations` names them from `paragraphs`. Null for one within a field,
 * which is live already, and for one `lost`: Word doesn't find it as often as
 * the text has it, so it can't be told from another.
 */
async function locateTyped(context, ask, edits, original) {
  const preview = !edits && original;
  const found = await locate(context);
  const paragraphs = found.body.paragraphs;
  paragraphs.load("items/text");
  await context.sync();
  const texts = paragraphs.items.map(({ text }) => text);
  const citations = await ask(texts, found.prefs);
  const controls = !preview && found.body.getContentControls();
  if (controls) controls.load("items/cannotEdit,items/cannotDelete");
  const hits = citations.map(({ paragraph, cite }) => {
    if (!paragraphs.items[paragraph]) throw new WordActionError("actionTypedChanged");
    const hits = paragraphs.items[paragraph].search(literal(cite), { matchCase: true });
    hits.load("items/text");
    return hits;
  });
  await context.sync();
  const local = found.all.filter(({ story }) => story === found.body);
  const looks = new Map();
  const locks = controls ? controls.items.filter((c) => c.cannotEdit || c.cannotDelete).map((c) => c.getRange()) : [];
  const probes = citations.map(({ paragraph, cite, nth }, at) => {
    // Word takes a straight quote for a curly one.
    const same = hits[at].items.filter((range) => range.text === cite);
    if (same.length !== texts[paragraph].split(cite).length - 1) return null;
    const range = same[nth];
    if (!range) return null;
    if (!preview && !looks.has(paragraph)) looks.set(paragraph, paragraphs.items[paragraph].getOoxml());
    return {
      bookmarks: !preview && range.getBookmarks(true, true),
      comments: !preview && range.getComments().load("items"),
      changes: !preview && globalThis.Office?.context?.requirements?.isSetSupported("WordApi", "1.6")
        && range.getTrackedChanges().load("items"),
      locks: locks.map((lock) => lock.compareLocationWith(range)),
      range, fields: local.map(({ result }) => result.compareLocationWith(range)),
      notes: found.notes.map(({ reference }) => reference.compareLocationWith(range)),
    };
  });
  if (edits) {
    // Search and formatting took separate batches. A range can move or
    // acquire new text while the earlier paragraph snapshot stays cached.
    const editable = loadEditable(context);
    context.document.load("changeTrackingMode");
    paragraphs.load("items/text");
    for (const probe of probes) probe?.range.load("text");
    // Disambiguation can rewrite even a live citation the search missed.
    // Read only results we would replace, in the last batch before writing.
    const rewritten = new Set(edits.filter((edit) => !edit.code_only).map(({ id }) => id));
    const live = found.fields.filter(({ id }) => rewritten.has(id))
      .map(({ note, result }) => ({ result, clean: protection(result, note), xml: result.getOoxml() }));
    await checkFields(context, found.fields, snapshot(found), "actionTypedChanged");
    if (!editable()) throw notEditable(context.document.activeWindow);
    if (paragraphs.items.length !== texts.length || paragraphs.items.some(({ text }, i) => text !== texts[i])
      || live.some(({ result, clean, xml }) => !clean() || !xml.value || localFormatting(xml.value, result.text)?.length !== 0)
      || probes.some((probe, i) => probe && probe.range.text !== citations[i].cite)) {
      throw new WordActionError("actionTypedChanged");
    }
    found.tracking = context.document.changeTrackingMode;
  } else await context.sync();
  for (const [paragraph, xml] of looks) looks.set(paragraph, localFormatting(xml.value, texts[paragraph]));
  const story = { body: found.body, number: 0 };
  const places = probes.map((probe, index) => {
    if (!probe) return "lost";
    if (!outsideFields(probe)) return "live";
    if (preview) return preview[index];
    if (probe.locks.some((p) => !precedes(p) && !follows(p) && p.value !== "Unrelated")) return "locked";
    if (probe.bookmarks.value.length || probe.comments.items.length) return "annotated";
    if (probe.changes && probe.changes.items.length) return "revised";
    const { paragraph, cite, nth } = citations[index];
    const spans = looks.get(paragraph);
    if (!spans) return "lost";
    if (spans === "revised") return spans;
    let from = 0;
    for (let i = 0; i <= nth; i++) from = texts[paragraph].indexOf(cite, i ? from + cite.length : 0);
    const direct = spans.filter(({ start, end }) => start < from + cite.length && end > from);
    if (!direct.length) return "text";
    // Only a whole anonymous title can carry its own italics into the field.
    // The rendered runs are checked again at preview and write.
    const refs = citations[index].references;
    const choices = refs?.length === 1 && refs[0].candidates;
    const record = choices?.length === 1 && choices[0].record;
    const title = record && !(record.author ?? record.editor)?.length && record.title;
    if (title && cite.startsWith("(") && cite[title.length + 1] === ","
      && cite.slice(1, title.length + 1).toLowerCase() === title.toLowerCase()
      && direct[0].start === from + 1 && direct.at(-1).end === from + title.length + 1
      && direct.every(({ italic, start }, i) => italic && (!i || direct[i - 1].end === start))) return "italic";
    return "formatted";
  });
  // Newly protected ranges are excluded separately. Keep checking every
  // position and the rest of the document against the original scan.
  const compared = places.map((place, i) => original && protectedPlace(place) ? original[i] : place);
  const clues = probes.map((probe, index) => {
    if (!["text", "italic"].includes(compared[index])) return null;
    const { range, fields, notes } = probe;
    return {
      range, text: citations[index].cite, story,
      key: [notes.filter(precedes).length, 0, 2 * fields.filter(precedes).length, index],
      footnotes: notes.filter((place, at) => precedes(place) && found.notes[at].kind === "n").length,
    };
  });
  return { found, clues, citations, places, revision: await revisionOf(texts, found, clues, compared) };
}

// Word gives inserted text the look of the text it replaces or follows, so a
// plain run says so. Small capitals need WordApiDesktop 1.3, which Word on the
// web lacks: there only a run that has them touches them.
function style(range, run) {
  const font = { italic: Boolean(run.italic), bold: Boolean(run.bold), underline: run.underline ? "Single" : "None" };
  // Each of the two also ends the other, so only plain text turns both off.
  if (["superscript", "subscript"].includes(run.script)) font[run.script] = true;
  else font.superscript = font.subscript = false;
  const { requirements } = globalThis.Office?.context ?? {};
  if (run.small_caps || requirements?.isSetSupported("WordApiDesktop", "1.3")) font.smallCaps = Boolean(run.small_caps);
  range.font.set(font);
}

/** Replace a field's visible text with the edit's styled runs. */
function write(field, edit, font = {}) {
  // The hanging indent goes on the field's paragraph before the text, so each
  // entry's new paragraph takes it on and Word keeps the whole write as one Undo step.
  const indent = (paragraph) => {
    paragraph.leftIndent = edit.indent.left_points;
    paragraph.firstLineIndent = edit.indent.first_line_points;
  };
  if (edit.indent) indent(field.result.paragraphs.getFirst());
  let first = true;
  edit.paragraphs.forEach((runs, paragraph) => {
    runs.forEach((run, index) => {
      const text = (paragraph && !index ? "\n" : "") + run.text;
      // Word for Windows puts text inserted after a run outside the field, so
      // every run goes at the end of the field's own result.
      style(field.result.insertText(text, first ? "Replace" : "End"), run);
      first = false;
    });
  });
  if (first) field.result.insertText(editText(edit), "Replace");
  if (Object.keys(font).length) field.result.font.set(font);
  if (edit.indent) {
    indent(field.result.paragraphs.getFirst());
    indent(field.result.paragraphs.getLast());
  }
}

// Queue both properties together on the last read before writing.
function reloadFields(fields) {
  for (const { field, result } of fields) {
    field.load("code");
    result.load("text");
  }
}

export async function apply(context, original, answer, beginWrite) {
  // The last read before the write, revisions included.
  const found = await locate(context, null, true);
  checkUnchanged(snapshot(found), original);
  return writeAll(context, found, original, answer, [], beginWrite);
}

/**
 * What the person decides is tracked if they track: new citations, and the
 * field `answer.own` whose reference, page or text they chose. The rest only
 * follows from it.
 */
async function writeAll(context, found, snapshot, answer, replacements, beginWrite) {
  const tracked = found.tracking !== "Off";
  const own = tracked && found.fields.find(({ id }) => id === answer.own);
  // Within the person's own tracked insertion, a change is a part of it.
  let decided;
  if (own && !(await missingFrom(context, "Original", [own.result]))[0]) {
    decided = { id: own.id, font: (await ownFonts(context, [own.result], false, found.fields))[0] };
  }
  const byId = new Map(found.fields.map((entry) => [entry.id, entry]));
  const newById = new Map(replacements.map((entry) => [entry.id, entry]));
  const texts = new Map(snapshot.fields.map((field) => [field.id, field.text]));
  const removing = [];
  for (const { id, remove_note } of answer.edits) {
    if (!remove_note) continue;
    const entry = byId.get(id);
    const owner = entry && found.notes.find(note => note.body === entry.story);
    if (!owner) throw new WordActionError("actionDocumentChanged");
    const alone = aloneInNote(owner.note, entry.result);
    removing.push(() => { if (alone()) entry.wholeNote = owner.note; });
  }
  const headings = await headingsAbove(context, answer.edits, byId);
  if (removing.length || headings.length) {
    reloadFields(found.fields);
    await context.sync();
    removing.forEach(check => check());
  }
  for (const edit of answer.edits) {
    if (newById.has(edit.id)) continue;
    const entry = byId.get(edit.id);
    if (!entry || entry.field.code !== edit.expect || entry.result.text !== texts.get(edit.id)) {
      throw new WordActionError("actionDocumentChanged");
    }
  }
  beginWrite?.();
  await untracked(context, found.tracking,
    (track) => {
      for (const { paragraph, was, now, plain } of headings) {
        if (paragraph.text !== was || !plain()) continue;
        if (now) paragraph.getRange("Content").insertText(now, "Replace");
        else paragraph.delete();
      }
      writeEdits(context, found, answer, byId, newById, decided, track);
    });
}

// The headings Ibis wrote right above a list, while they still say so. The
// caller's next read brings what `plain` asks.
async function headingsAbove(context, edits, byId) {
  const headings = edits.filter(({ id, heading }) => heading && byId.has(id)).map(({ id, heading }) => ({
    ...heading, paragraph: byId.get(id).result.paragraphs.getFirst().getPreviousOrNullObject(),
  }));
  if (!headings.length) return [];
  for (const { paragraph } of headings) paragraph.load("isNullObject,text");
  await context.sync();
  const ours = headings.filter(({ paragraph, was }) => !paragraph.isNullObject && paragraph.text === was);
  for (const heading of ours) {
    heading.paragraph.load("text");
    heading.plain = protection(heading.paragraph.getRange());
  }
  return ours;
}

function writeEdits(context, found, answer, byId, newById, decided, track) {
  for (const edit of answer.edits) {
    const replacement = newById.get(edit.id);
    track(Boolean(replacement) && found.tracking !== "Off");
    if (replacement) {
      const { range, newNote, font } = replacement;
      if (replacement.caret) {
        const { field, note } = placeSteps(range, replacement.paragraph, replacement.steps, font, replacement);
        write(field, edit, font);
        (note ? note.reference : field).select("End");
        continue;
      }
      const field = newNote
        ? newField(range.getRange("Start").insertFootnote("").body.getRange("Start"), "Start", edit.code)
        : newField(range, "Replace", edit.code, font);
      write(field, edit, newNote ? undefined : font);
      if (newNote) range.delete();
      continue;
    }
    const entry = byId.get(edit.id);
    // Written in place, the old code and text would stay beside the new. So
    // a new field takes the old one's place, and a reviewer can pick either.
    if (edit.id === decided?.id && !edit.code_only) {
      track(true);
      entry.field.select("End");
      write(newField(context.document.getSelection(), "End", edit.code, decided.font), edit, decided.font);
      entry.field.delete();
      continue;
    }
    if (!edit.code) {
      if (edit.text) {
        if (entry.result.text !== edit.text) entry.result.insertText(edit.text, "Replace");
        entry.field.unlink();
        continue;
      }
      (entry.wholeNote ?? entry.field).delete();
      continue;
    }
    entry.field.code = edit.code;
    entry.field.showCodes = false;
    if (edit.code_only) continue;
    write(entry.field, edit);
  }
  // Word's Undo does not bring the preferences back, so each citation says what it is written in.
  if (answer.prefs !== found.prefs) writePrefs(found, answer.prefs);
}

// Placeholders, or the typed citations a scan found, where they are now.
const protectedPlace = (place) => ["annotated", "revised", "locked"].includes(place);
const relocate = (context, { citations, places }, edits) => citations
  ? locateTyped(context, async () => citations, edits, places)
  : locateClues(context, Boolean(edits));

function plan(found, clues, selected, notes) {
  const replacements = selected.map(({ index }) => {
    const clue = clues[index];
    if (!clue) throw new WordActionError("actionCluesChanged");
    const newNote = notes && !clue.story.number;
    return {
      ...clue, id: `clue-${index}`, newNote, footnote: newNote || clue.story.kind === "n",
      number: newNote ? clue.footnotes + 1 : clue.story.number,
    };
  });
  const original = snapshot(found);
  const entries = [
    ...found.fields.map((entry, at) => ({ ...entry, footnote: entry.id.startsWith("n"), value: original.fields[at] })),
    ...replacements.map((entry) => ({ ...entry, value: { id: entry.id, code: PLACEHOLDER, text: "", note: entry.number } })),
  ].sort(order);
  let addedNotes = 0;
  const fields = entries.map(({ value, newNote, footnote }) => {
    const offset = footnote ? addedNotes : 0;
    if (newNote) addedNotes += 1;
    return { ...value, note: value.note + offset };
  });
  return { fields, prefs: original.prefs, original: original.fields, replacements };
}

/**
 * The document's headings, and for each citation the last heading before it:
 * the field itself, or its note's reference mark in the main text.
 */
// Whether text ends in a word or punctuation that a citation after it needs a space after.
export const spaceAfter = (text) => /[^\s\u0002-\u000e([{“‘"'/–—-]$/.test(text);

async function sections(context, found, paragraphs) {
  const headings = paragraphs.items.filter((paragraph) => /^Heading[1-9]$/.test(paragraph.styleBuiltIn));
  if (!headings.length || !found.fields.length) return { headings: [], under: {} };
  for (const heading of headings) heading.load("text");
  const anchor = (entry) => found.notes.find(({ kind, number }) => entry.id.startsWith(`${kind}${number}.`))?.reference ?? entry.result;
  const places = found.fields.map((entry) => headings.map((heading) => heading.getRange("Start").compareLocationWith(anchor(entry))));
  await context.sync();
  const under = {};
  found.fields.forEach((entry, at) => {
    under[entry.id] = places[at].findLastIndex(({ value }) => value === "Before");
  });
  return {
    headings: headings.map((heading) => ({ text: heading.text.trim(), level: Number(heading.styleBuiltIn.slice(7)) })),
    under,
  };
}

function paragraphFacts(paragraph) {
  return {
    text: paragraph.text,
    style: paragraph.styleBuiltIn,
    outline_level: /^Heading[1-9]$/.test(paragraph.styleBuiltIn) ? Number(paragraph.styleBuiltIn.slice(7)) : null,
  };
}

function loadEditable(context, window = context.document.activeWindow) {
  const doc = context.document;
  window.load("isActive");
  doc.load("isReadOnly,protectionType");
  return () => window.isActive && !doc.isReadOnly && doc.protectionType === "NoProtection";
}

/** Why a loaded document can't be written: protected, or no longer the one in front. */
function notEditable(window) {
  return new WordActionError(window.isActive ? "actionProtected" : "actionDocumentChanged");
}

function locateCaret(found, range) {
  const fields = found.all.filter((entry) => entry.story === found.body)
    .map(({ result }) => result.compareLocationWith(range));
  const marks = found.notes.map(({ reference }) => reference.compareLocationWith(range));
  return () => {
    if (![...fields, ...marks].every((place) => precedes(place) || follows(place))) {
      // Inside a citation or a note mark.
      throw new WordActionError("actionSelection");
    }
    return {
      caret: true, story: { number: 0 },
      key: [marks.filter(precedes).length, 0, 2 * fields.filter(precedes).length, 0],
      footnotes: marks.filter((place, at) => precedes(place) && found.notes[at].kind === "n").length,
    };
  };
}

// How Word's text shows a note's reference mark.
const NOTE_MARK = "\u0002";

/**
 * The text of the paragraph before the cursor, without what the person deleted
 * under Track Changes. After a raised citation it ends in a note's mark, so
 * the engine keeps the next number apart: 1 and 2 would read as 12.
 */
async function textBefore(context, preceding, range, reload = []) {
  if (!preceding.text) return "";
  const kept = preceding.getReviewedText("Current");
  const last = preceding.fields.items.filter(isZotero).at(-1)?.result;
  const between = last?.getRange("End").expandTo(range);
  between?.load("text");
  last?.font.load("superscript");
  reloadFields(reload);
  await context.sync();
  // Only a deletion makes it shorter; a mark at the end is there either way.
  const deleted = kept.value.length < preceding.text.length && !preceding.text.endsWith(NOTE_MARK);
  const text = deleted ? kept.value : preceding.text;
  return last?.font.superscript && !between.text ? text + NOTE_MARK : text;
}

async function captureInsertion(context, bibliography, original, found) {
  const doc = context.document;
  const window = original?.window ?? doc.activeWindow;
  const selection = doc.getSelection();
  const range = selection.getRange("End");
  const body = range.parentBody;
  body.load("type");
  const same = original?.selection.compareLocationWith(selection);
  const collapsed = selection.compareLocationWith(range);
  const editable = loadEditable(context, window);
  await context.sync();
  if (!editable()) throw notEditable(window);
  if (same && same.value !== "Equal") throw new WordActionError("actionDocumentChanged");
  if (!["MainDoc", "Section", "TableCell"].includes(body.type)) throw new WordActionError("actionSelection");
  const paragraph = range.paragraphs.getFirst();
  const paragraphs = bibliography ? doc.body.paragraphs : null;
  const previous = bibliography ? paragraph.getPreviousOrNullObject() : null;
  const next = bibliography ? paragraph.getNextOrNullObject() : null;
  const preceding = paragraph.getRange("Start").expandTo(range);
  paragraph.load("text,styleBuiltIn");
  previous?.load("isNullObject,text,styleBuiltIn");
  next?.load("isNullObject,text,styleBuiltIn");
  preceding.load("text");
  preceding.fields.load("items/code");
  paragraphs?.load("items/text,items/styleBuiltIn");
  const stillSelected = selection.compareLocationWith(doc.getSelection());
  const stillEditable = loadEditable(context, window);
  const caret = found ? locateCaret(found, range) : null;
  if (caret) reloadFields(found.fields);
  await context.sync();
  if (!stillEditable()) throw notEditable(window);
  if (stillSelected.value !== "Equal") throw new WordActionError("actionDocumentChanged");
  const before = bibliography ? preceding.text : await textBefore(context, preceding, range, found?.fields);
  const facts = {
    selection: collapsed.value === "Equal" ? "caret" : "range",
    paragraph: paragraphFacts(paragraph),
    previous: previous && !previous.isNullObject ? paragraphFacts(previous) : null,
    next: next && !next.isNullObject ? paragraphFacts(next) : null,
    outline: paragraphs ? paragraphs.items.map(paragraphFacts).filter((entry) => entry.outline_level) : [],
    preceding: before,
  };
  if (original && JSON.stringify(facts) !== JSON.stringify(original.facts)) throw new WordActionError("actionDocumentChanged");
  return { window, selection, range, paragraph, facts, bibliography, caret: caret?.() };
}

// Ask for any asynchronous work before the final comparison in Word.
async function readyToInsert(context, placement, target, original, insert) {
  const { steps } = await placement({ at: target.facts, insert });
  if (!steps) throw new WordActionError("actionDocumentChanged");
  const found = await locate(context);
  checkUnchanged(snapshot(found), original);
  const current = await captureInsertion(context, target.bibliography, target, found);
  return { ...current, found, steps };
}

function placeSteps(range, paragraph, steps, font, made) {
  let field, note, space;
  for (const step of steps) {
    switch (step.step) {
      case "paragraph-after":
        paragraph = paragraph.insertParagraph("", "After");
        range = paragraph.getRange("Start");
        break;
      case "paragraph-before": {
        const made = paragraph.insertParagraph(step.text, "Before");
        made.styleBuiltIn = step.style === -1 ? "Normal" : `Heading${-step.style - 1}`;
        break;
      }
      case "set-style":
        paragraph.styleBuiltIn = step.id === -1 ? "Normal" : `Heading${-step.id - 1}`;
        range = paragraph.getRange("Start");
        break;
      case "insert-text":
        space = range.insertText(step.text, "End");
        break;
      case "insert-field":
        note = step.footnote ? range.insertFootnote("") : null;
        made.note = note;
        field = note ? newField(note.body.getRange("Start"), "Start", step.code)
          : space ? newField(space, "After", step.code, font) : newField(range, "End", step.code, font);
        made.field = field;
        break;
    }
  }
  return { field, note };
}

// Treat the caret as a zero-width clue. This uses the same document order
// and footnote numbering as Cite All. Nothing is placed until the citation is
// written, so Word sees one change with the result and any renumbering.
async function project(context, target, original, insert, placement) {
  if (target.bibliography) {
    // A list's code remembers the heading that comes with it.
    const { steps } = await placement({ at: target.facts, insert });
    insert = { ...insert, code: steps?.find(({ step }) => step === "insert-field")?.code ?? insert.code };
  }
  const found = await locate(context);
  checkUnchanged(snapshot(found), original);
  const { range } = target;
  const position = locateCaret(found, range);
  const [font] = await ownFonts(context, [range], true, found.fields);
  const caret = position();
  const ordered = plan(found, [caret], [{ index: 0 }], insert.footnote);
  const added = ordered.replacements[0];
  Object.assign(ordered.fields.find(field => field.id === added.id), { code: insert.code, new_note: added.newNote });
  return { ...ordered, insert, target, caret, font, notes: found.notes.length, tracked: original.tracked, before: original };
}

async function insertCitation(context, placement, pending, answer, beginWrite) {
  const { insert, target, caret, font, before, replacements } = pending;
  const [replacement] = replacements;
  const edit = answer.edits.find(({ id, expect }) => id === replacement.id && expect === insert.code);
  if (!edit) throw new WordActionError("actionFieldMissing");
  const now = await readyToInsert(context, placement, target, before, { ...insert, code: edit.code });
  if (caret.footnotes !== now.caret.footnotes || caret.key.some((part, at) => part !== now.caret.key[at])) {
    throw new WordActionError("actionDocumentChanged");
  }
  Object.assign(replacement, { range: now.range, paragraph: now.paragraph, steps: now.steps, font: insert.footnote ? undefined : font });
  try {
    await writeAll(context, now.found, before, answer, replacements, beginWrite);
  } catch (error) {
    // A lost reply can hide a complete citation. Only withdraw an empty
    // insertion, by the handle Word gave this call.
    if (error.word !== "actionTracking" && replacement.note) {
      await withdrawEmptyNote(context, replacement, edit).catch(() => {});
    }
    throw error;
  }
}

async function withdrawEmptyNote(context, { note, field }, edit) {
  const result = field?.result;
  const alone = aloneInNote(note, result);
  field?.load("code");
  result?.load("text");
  await context.sync();
  if (!alone() || field && (result.text !== "" || field.code.trim() !== edit.code.trim())) return;
  note.delete();
  await context.sync();
}

// The end of what precedes a place is enough for the engine to space it.
const ending = (text) => Array.from(text).slice(-2).join("");
// The paragraph up to `end`.
const upTo = (place, end) => place.paragraphs.getFirst().getRange("Start").expandTo(end);

const footnotesBefore = ({ notes }, { key: [at] }) => notes.filter(({ kind, location }) => kind === "n" && location < at).length;

// Reading a note's own list again makes Word for Windows drop the fields it
// gave before. Count them in a range of their own.
const fieldsIn = (body) => body.getRange().fields;

// A range with a pending change or an anchor must survive. Hidden bookmarks
// include the targets of Word's NOTEREF fields. WordApi 1.5 exposes
// formatting revisions only through the range's Open XML.
function protection(range, inNote) {
  const bookmarks = range.getBookmarks(true, true);
  const comments = commentsOn(range, inNote);
  const supports = globalThis.Office?.context?.requirements?.isSetSupported("WordApi", "1.6");
  const changes = supports === false ? null : range.getTrackedChanges();
  changes?.load("items");
  const xml = changes ? null : range.getOoxml();
  const revised = /<w:(?:ins|del|moveFrom|moveTo|rPrChange|pPrChange)\b/;
  return () => bookmarks.value?.length === 0 && !comments.items.length
    && (changes ? !changes.items.length : Boolean(xml.value) && !revised.test(xml.value));
}

// Queue one read for all sources. Repeat it after making the copies, while
// every original still exists. A number or a search hit alone is no anchor.
function source(item, copied = false) {
  const { entries, holder, gap, start } = item;
  const checks = entries.map(({ note, result }) => protection(result, note));
  if (!holder) {
    const whole = start.expandTo(item.end);
    const pictures = whole.inlinePictures;
    pictures.load("items");
    checks.push(protection(whole), () => !pictures.items.length);
  }
  if (gap && holder && copied) checks.push(protection(gap));
  else if (gap) {
    gap.load("text");
    const ends = gap.getRange("End").compareLocationWith(start);
    checks.push(protection(gap), () => gap.text === " " && ends.value === "Equal");
  }
  if (holder) {
    const { body, reference } = holder;
    body.load("text");
    const lists = [fieldsIn(body), body.inlinePictures, body.tables];
    for (const list of lists) list.load("items");
    reference.load("text");
    const mark = ["Current", "Original"].map((version) => reference.getReviewedText(version));
    checks.push(protection(reference), protection(body.getRange(), true),
      () => reference.text === item.mark && reviewed(mark[0]) === reviewed(mark[1]) && lists[0].items.length === entries.length
        && !lists[1].items.length && !lists[2].items.length && body.text === item.text);
  }
  return () => checks.every((check) => check());
}

async function measure(context, notes, ids, original, previous) {
  const found = await locate(context);
  checkUnchanged(snapshot(found), original);
  if (found.notes.length !== original.notes) throw new WordActionError("actionDocumentChanged");
  const moving = found.fields.filter(({ id }) => ids.has(id));
  const items = [];
  if (notes) {
    for (const entry of moving) {
      entry.field.select("Start");
      const start = context.document.getSelection();
      const before = upTo(start, start);
      const body = start.parentBody;
      body.load("type");
      entry.field.select("End");
      const end = context.document.getSelection().getRange("End");
      const left = start.compareLocationWith(entry.result);
      const right = end.compareLocationWith(entry.result);
      items.push({ entries: [entry], before, start, end,
        supported: () => ["MainDoc", "Section", "TableCell"].includes(body.type) && precedes(left) && follows(right) });
    }
  } else {
    for (const holder of found.notes) {
      const entries = moving.filter((entry) => entry.story === holder.body);
      if (!entries.length) continue;
      const start = holder.reference.getRange("Start");
      items.push({ holder, entries, start, before: upTo(holder.reference, start) });
    }
  }
  const editable = loadEditable(context);
  for (const item of items) {
    item.before.load("text");
    if (previous) item.gap = previous.get(item.entries[0].id)?.gap;
    else {
      item.gaps = item.before.search(" ");
      item.gaps.load("items");
    }
    item.current = item.before.getReviewedText("Current");
    item.original = item.before.getReviewedText("Original");
    item.plain = source(item);
  }
  context.document.load("changeTrackingMode");
  const clean = await checkFields(context, found.fields, original);
  if (!editable()) throw notEditable(context.document.activeWindow);
  for (const item of items) {
    const { entries, holder, before } = item;
    const prior = previous?.get(entries[0].id);
    item.text = holder?.body.text;
    item.mark = holder?.reference.text;
    item.place = {
      ids: entries.map(({ id }) => id), before: ending(reviewed(item.current)), notes_before: footnotesBefore(found, entries[0]),
    };
    if (holder) {
      let outside = item.text;
      for (const { result } of entries) outside = outside.replace(result.text, () => "");
      item.place.outside = outside;
    }
    if (!previous && before.text.endsWith(" ")) {
      item.gap = item.gaps.items.at(-1);
      if (item.gap) item.adjacent = source(item);
    }
    item.safe = item.plain() && entries.every(({ id }) => clean.has(id))
      && ending(before.text) === item.place.before && ending(reviewed(item.original)) === item.place.before
      && (holder || item.supported()) && (!before.text.endsWith(" ") || item.gap)
      && (!previous || prior && prior.text === item.text && prior.mark === item.mark && JSON.stringify(prior.place) === JSON.stringify(item.place));
  }
  if (items.some((item) => item.adjacent)) await context.sync();
  return items.filter((item) => item.safe && (!item.adjacent || item.adjacent()))
    .sort((a, b) => order(a.entries[0], b.entries[0]));
}

// Read revisions alongside the last code and text load, including a change
// whose current spelling happens to be identical to the old one.
async function checkFields(context, entries, original, error = "actionDocumentChanged") {
  const expected = new Map(original.fields.map((field) => [field.id, field]));
  const { deleted, cause, inserted } = await trackedParts(context, entries, entries);
  const clean = new Set();
  entries.forEach(({ id, field, result }, at) => {
    const old = expected.get(id);
    if (field.code !== old.code || result.text !== old.text || deleted[at] ||
        Boolean(cause[at]) !== Boolean(old.held) || inserted[at] !== Boolean(old.inserted)) throw new WordActionError(error);
    if (!cause[at] && !inserted[at]) clean.add(id);
  });
  return clean;
}

// A tracked deletion can leave the same words visible. Check before giving
// up the original and again before taking back a failed copy.
function intactCopy({ field, result, code, note }, text) {
  const clean = protection(result, note);
  return () => field.code.trim() === code.trim() && result.text === text && clean();
}

// Word supplies the mark and a space. Never trim the person's own spaces.
function aloneInNote({ body, reference }, result) {
  reference.load("text");
  body.load("text");
  const lists = [fieldsIn(body), body.inlinePictures, body.tables];
  for (const list of lists) list.load("items");
  const mark = protection(reference), plain = protection(body.getRange(), true);
  return () => {
    const text = result ? result.text : "";
    return mark() && reference.text === NOTE_MARK && plain() && lists[0].items.length === Number(Boolean(result))
      && !lists[1].items.length && !lists[2].items.length && [text, NOTE_MARK + text, NOTE_MARK + " " + text].includes(body.text);
  };
}

// Only the handles returned by this insertion can identify its copies.
// A failed insertion batch cannot vouch for a result other than the one requested.
async function removeCopies(context, copies) {
  reloadFields(copies);
  context.document.load("changeTrackingMode");
  for (const copy of copies) {
    copy.clean = intactCopy(copy, copy.written ?? copy.text);
    if (copy.space) {
      copy.space.load("text");
      const plain = protection(copy.space);
      const next = copy.space.compareLocationWith(copy.placed);
      copy.removeSpace = () => plain() && copy.space.text === copy.before && next.value === "AdjacentBefore";
    }
    if (!copy.note) continue;
    copy.alone = aloneInNote(copy.note, copy.result);
  }
  await context.sync();
  const ours = copies.filter((copy) => copy.clean());
  if (!ours.length) return !copies.length;
  await untracked(context, context.document.changeTrackingMode, () => {
    for (const { field, note, alone, space, removeSpace } of ours) {
      (alone?.() ? note : field).delete();
      if (removeSpace?.()) space.delete();
    }
  });
  return ours.length === copies.length;
}

async function convert(context, steps, measured, original) {
  const ids = new Set(steps.flatMap((step) => (step.citations ?? [step]).map(({ id }) => id)));
  const items = await measure(context, measured.notes, ids, original, measured.byId);
  const byId = new Map(items.map((item) => [item.entries[0].id, item]));
  const plan = steps.map((step) => {
    const item = byId.get(step.id ?? step.citations[0].id);
    if (!item || step.remove && (!item.gap || item.gap.text !== step.remove)
        || step.citations && step.citations.length !== item.entries.length
        || step.citations?.some(({ id }, at) => item.entries[at]?.id !== id)) throw new WordActionError("actionDocumentChanged");
    return { step, item };
  });
  const copies = [];
  const copy = (at, where, entry, extra) => {
    const { field: { code }, result } = entry;
    const made = placeField(at, where, code);
    made.field.result.insertText(result.text, "Replace");
    entry.copy = { ...made, result: made.field.result, code, text: result.text, ...extra };
    copies.push(entry.copy);
    // Read in the insertion batch itself. A later read could already include
    // someone's edit, indistinguishable then from a mistake by Word.
    entry.copy.delivered = entry.copy.result.getReviewedText("Current");
    return made.placed;
  };
  const mode = context.document.changeTrackingMode;
  const insert = () => {
    for (const { step, item } of plan) {
      if (step.step === "to-note") {
        item.note = item.end.insertFootnote("");
        copy(item.note.body.getRange("Start"), "Start", item.entries[0], { note: item.note });
      } else {
        let at = item.before, where = "End";
        for (const [index, citation] of step.citations.entries()) {
          if (citation.before) {
            at = at.insertText(citation.before, where);
            where = "After";
          }
          at = copy(at, where, item.entries[index], citation.before ? { space: at, before: citation.before } : {});
          where = "After";
        }
      }
    }
  };
  // Word for Windows widens the handles it gave: a new note's text takes in the
  // note put in before it, and an old mark the citation put next to it, which
  // would go with the note. Take every note anew, by its place in the document.
  let anew = false;
  const renew = async () => {
    const body = context.document.body;
    const lists = { n: body.footnotes, e: body.endnotes };
    for (const list of Object.values(lists)) list.load("items");
    await context.sync();
    const items = plan.map(({ item }) => item);
    const made = items.filter(({ note }) => note).sort((a, b) => order(a.entries[0], b.entries[0]))
      .map((item, at) => ({ item, note: lists.n.items[at + item.place.notes_before] }));
    const places = made.map(({ item, note }) => note?.reference.compareLocationWith(item.note.reference));
    const old = items.filter(({ holder }) => holder).map((item) => ({ item, note: lists[item.holder.kind].items[item.holder.number - 1] }));
    await context.sync();
    if (!places.every((place) => place?.value === "Equal") || !old.every(({ note }) => note)) throw new WordActionError("actionHalfway");
    for (const { item, note } of made) item.note = item.entries[0].copy.note = note;
    // source() below reads the mark and the words again before anything goes.
    for (const { item, note } of old) item.holder = { ...item.holder, note, reference: note.reference, body: note.body };
    anew = true;
  };
  try {
    await untracked(context, mode, insert);
    await renew();
    const checks = items.map((item) => source(item, true));
    for (const copy of copies) {
      copy.written = reviewed(copy.delivered);
      checks.push(intactCopy(copy, copy.text));
    }
    for (const { item } of plan) {
      if (item.holder) {
        // Compare whole inserted ranges, including field delimiters. Only
        // our own spaces and fields may intervene before the note mark.
        let next = item.holder.reference;
        for (const { copy } of [...item.entries].reverse()) {
          if (copy.space) {
            copy.space.load("text");
            checks.push(protection(copy.space), () => copy.space.text === copy.before);
          }
          for (const part of [copy.placed, copy.space].filter(Boolean)) {
            const location = part.compareLocationWith(next);
            checks.push(() => location.value === "AdjacentBefore");
            next = part;
          }
        }
      } else {
        item.entries[0].field.select("End");
        const end = context.document.getSelection().getRange("End");
        const location = end.compareLocationWith(item.note.reference.getRange("Start"));
        const fields = fieldsIn(item.note.body);
        fields.load("items");
        checks.push(protection(item.note.reference), protection(item.note.body.getRange(), true),
          () => location.value === "Equal" && fields.items.length === 1);
      }
    }
    reloadFields(copies);
    context.document.load("changeTrackingMode");
    await checkFields(context, items.flatMap(({ entries }) => entries), original, "actionHalfway");
    if (context.document.changeTrackingMode !== mode || !checks.every((check) => check())) {
      throw new WordActionError("actionHalfway");
    }
  } catch (error) {
    if (!anew) await renew().catch(() => {});
    if (!await removeCopies(context, copies).catch(() => false)) {
      throw new WordActionError("actionCopiesLeft", {}, { cause: error });
    }
    throw error;
  }
  await untracked(context, mode, () => {
    for (const { step, item } of plan) {
      if (item.holder) item.holder.note.delete();
      else {
        item.entries[0].field.delete();
        if (step.remove) item.gap.delete();
      }
    }
  });
}

/** The document side for `client.mjs`, inside one `Word.run`. */
export function document(context, placement, engine) {
  let measured, target, pending, projected;
  return {
    app: "word",
    review: async review => (await engine({ review })).review,
    halfway: "actionHalfway",
    read: async ({ selection } = {}) => {
      if (!selection) {
        if (!projected) {
          pending = undefined;
          return read(context);
        }
        projected = false;
        return pending;
      }
      // The list and its headings refer to the same fields. Load the paragraph
      // styles with the survey instead of locating all the fields again.
      const paragraphs = context.document.body.paragraphs;
      paragraphs.load("items/styleBuiltIn");
      const found = await locate(context, context.document.getSelection());
      return { ...snapshot(found), caret: found.caret, sections: await sections(context, found, paragraphs) };
    },
    async capture(bibliography) {
      pending = undefined;
      target = await captureInsertion(context, bibliography);
    },
    async apply(original, answer, beginWrite) {
      if (pending) {
        const planned = pending;
        pending = undefined;
        await insertCitation(context, placement, planned, answer, beginWrite);
        return;
      }
      return apply(context, original, answer, beginWrite);
    },
    async clues() {
      const { clues, revision } = await locateClues(context);
      return { clues: clues.map(({ query, text }) => ({ query, text })), revision };
    },
    /** The citations that are only text, by the engine's `lookup` of the paragraphs. */
    async typed(lookup) {
      const { citations, places, revision } = await locateTyped(context, lookup);
      return { citations, places, revision };
    },
    async links(scan, selected, notes, format, style) {
      const writing = arguments.length === 5;
      const current = await relocate(context, scan);
      const check = ({ revision }) => {
        if (revision !== scan.revision) throw scanStale(scan);
      };
      check(current);
      const ordered = plan(current.found, current.clues, selected, notes);
      const answer = await format(ordered);
      if (!writing) return answer;
      // The library may have changed since the preview. Check the very
      // edits we will write before queuing any changes in Word.
      if (scan.citations) {
        const changes = changedWords(await typedEdits(this, selected, answer, scan), scan.count ?? 0);
        if (changes) return changes;
      }
      const fonts = await ownFonts(context, selected.map(({ index }) => current.clues[index].range));
      const now = await relocate(context, scan, answer.edits);
      check(now);
      if (scan.citations) {
        const skipped = selected.filter(({ index }) => protectedPlace(now.places[index]));
        if (skipped.length) return { skipped: skipped.map(({ index }) => index) };
      }
      const ready = plan(now.found, now.clues, selected, notes);
      if (!ready.replacements.every(({ id }) => answer.edits.some((edit) => edit.id === id && edit.expect === PLACEHOLDER))) {
        throw new WordActionError("actionCluesNotFormatted");
      }
      const links = selected.map(({ index, references }, i) => {
        const { id, text } = ready.replacements[i];
        const edit = answer.edits.find((edit) => edit.id === id);
        ready.fields.find((field) => field.id === id).text = text;
        const records = citationData(edit)?.citationItems?.map(({ itemData }) => itemData);
        if (!records) throw new WordActionError("actionCluesNotFormatted");
        return { id, references, records, says: editText(edit), runs: edit.paragraphs, others: answer.edits.length - selected.length };
      });
      let projected = true;
      const doc = {
        read() {
          if (!projected) return read(context);
          projected = false;
          return ready;
        },
        async apply(_, rendered, begin) {
          const latest = await relocate(context, scan, rendered.edits);
          check(latest);
          if (scan.citations && selected.some(({ index }) => protectedPlace(latest.places[index]))) throw scanStale(scan);
          const { replacements } = plan(latest.found, latest.clues, selected, notes);
          replacements.forEach((entry, i) => { entry.font = fonts[i]; });
          await writeAll(context, latest.found, snapshot(latest.found), rendered, replacements, begin);
        },
      };
      let started = false;
      try {
        const { written } = await run("link", { links, style, defaultStyle: true }, doc, engine, () => { started = true; });
        return { written };
      } catch (error) {
        if (error?.word === "actionTracking" || !scan.citations || !started) throw error;
        return { partial: true };
      }
    },
    async project(insert, original) {
      pending = await project(context, target, original, insert, placement);
      projected = true;
      return pending.replacements[0].id;
    },
    // Citations and bibliographies become their text, and the document
    // forgets its citation preferences, as Zotero's Unlink Citations does.
    async unlink(original) {
      const found = await locate(context);
      checkUnchanged(snapshot(found), original);
      await untracked(context, found.tracking, () => {
        for (const { field } of found.fields) field.unlink();
        for (const item of found.properties.items) if (item.key.startsWith(PREF)) item.delete();
      });
      return found.fields.length;
    },
    async places(notes, ids, original) {
      const items = await measure(context, notes, new Set(ids), original);
      measured = { notes, byId: new Map(items.map((item) => [item.entries[0].id, item])) };
      return items.map(({ place }) => place);
    },
    convert: (steps, original) => convert(context, steps, measured, original),
    async tracking() {
      context.document.load("changeTrackingMode");
      await context.sync();
      return (context.document.changeTrackingMode ?? "Off") !== "Off";
    },
    // Text typed at the cursor, as a quotation before its citation; never over a selection.
    async type(text, beginWrite = () => {}) {
      const target = await captureInsertion(context, false);
      const { steps } = await placement({
        at: target.facts, insert: { kind: "citation", code: "", footnote: false },
      });
      if (!steps) throw new WordActionError("actionDocumentChanged");
      const { range } = await captureInsertion(context, false, target);
      const prefix = steps.find((step) => step.step === "insert-text")?.text ?? "";
      const quotation = prefix + text;
      beginWrite();
      const typed = range.insertText(quotation, "End");
      typed.select("End");
      await context.sync();
      return {
        async remove() {
          // The range can grow over the person's edits while the engine formats the citation.
          typed.load("text");
          await context.sync();
          if (typed.text !== quotation) throw new WordActionError("actionDocumentChanged");
          typed.delete();
          await context.sync();
        },
      };
    },
    // Shows a citation in the text: its field, or its note's reference mark.
    async reveal(id) {
      const found = await locate(context);
      const entry = found.fields.find((item) => item.id === id);
      if (!entry) return false;
      const holder = found.notes.find(({ kind, number }) => id.startsWith(`${kind}${number}.`));
      (holder ? holder.reference : entry.field.result).select();
      await context.sync();
      return true;
    },
  };
}

// PowerPoint and Excel have no fields, so a citation there is plain text. The
// fields it would be stay in the file's add-in settings, so the next citation
// numbers on and the reference list holds every work cited. Text already in
// the file does not change when the style does.
const LEDGER = "ibis-fields";

/**
 * The document side for `client.mjs` in PowerPoint or Excel. The worksheet
 * cell handles one entry per row. On slides, `around` can return `settle`
 * to space the citation once it is in.
 */
export function textDocument(office, { cell, nowhere, unsaved, around = async () => ({ before: "", keep: "" }) }) {
  const settings = office.context.document.settings;
  const stored = () => structuredClone(settings.get(LEDGER) ?? { prefs: null, fields: [] });
  const pending = [];
  let before = "", savedList, target;
  const read = async () => {
    const { prefs, fields, list } = stored();
    // The list belongs to this export only. It must not become a source
    // for the next one in another slide or worksheet.
    if (savedList && list?.id === savedList) fields.push(list);
    savedList = undefined;
    return { prefs, fields: [...fields, ...pending] };
  };
  const call = (failure, method, ...args) => new Promise((resolve, reject) => method(...args, (result) => {
    if (result.status === office.AsyncResultStatus.Succeeded) resolve(result.value);
    else reject(new Error(failure));
  }));
  const put = (value) => call(nowhere, office.context.document.setSelectedDataAsync.bind(office.context.document), value,
    { coercionType: office.CoercionType.Text });
  async function type(text, beginWrite = () => {}) {
    const at = cell ? target ?? await cell(false) : await around();
    const joined = `${at.keep}${spaceAfter(at.before) ? " " : ""}${text}`;
    if (cell) return at.write([joined], beginWrite);
    beginWrite();
    await put(joined);
    await at.settle?.(text);
  }
  return {
    app: "word",
    type,
    read,
    async capture(bibliography) {
      if (cell) target = await cell(bibliography);
    },
    async project({ code }) {
      const id = `t${stored().fields.length + pending.length + 1}`;
      pending.push({ id, code, text: "", note: 0 });
      return id;
    },
    async apply(snapshot, answer, beginWrite) {
      checkUnchanged(await read(), snapshot);
      const edits = new Map(answer.edits.map((edit) => [edit.id, edit]));
      if (answer.edits.some(edit => !edit.code)) throw new WordActionError("actionDocumentChanged");
      const ledger = stored();
      ledger.prefs = answer.prefs;
      delete ledger.list;
      ledger.fields = ledger.fields.map((field) => {
        const edit = edits.get(field.id);
        return edit ? { ...field, code: edit.code, text: edit.code_only ? field.text : editText(edit) } : field;
      });
      let inserted = false;
      for (const field of pending) {
        const edit = edits.get(field.id);
        if (!edit) continue;
        const lines = edit.paragraphs.map((runs) => runs.map((run) => run.text).join(""));
        if (isBibliography(edit)) {
          if (cell) await (target ?? await cell(true)).write(lines, beginWrite);
          else {
            const at = await around();
            beginWrite?.();
            await put(lines.join("\n"));
            await at.settle?.(lines.join("\n"), { space: false });
          }
          savedList = field.id;
          ledger.list = { id: savedList, code: edit.code, text: lines.join("\n"), note: 0 };
          inserted = true;
          continue;
        }
        const text = lines.join("\n");
        await type(before ? `${before} ${text}` : text, beginWrite);
        ledger.fields.push({ id: field.id, code: edit.code, text, note: 0 });
        inserted = true;
      }
      pending.length = 0;
      settings.set(LEDGER, ledger);
      try {
        await call(unsaved, settings.saveAsync.bind(settings));
      } catch (error) {
        if (!inserted) throw error;
        // The host has already inserted the text. Keep the in-memory ledger
        // for verification and warn that it could not be saved with the file.
        return unsaved;
      }
    },
    // A quotation goes in with its citation, in one piece.
    async quote(text) {
      before = text;
      return {
        async remove() {
          before = "";
        },
      };
    },
    reveal: async () => false,
  };
}
