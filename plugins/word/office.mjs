// SPDX-License-Identifier: MIT
// The document side of the Word add-in, through Office.js (WordApi 1.5): the
// same Zotero fields and document properties `mac.mjs` writes through Apple
// Events, so one document refreshes in either, and in Zotero. `client.mjs`
// decides what to write; this reads and writes it.
//
// A field is `b<n>` (the nth field of the main text), `n<note>.<n>` (in a
// footnote) or `e<note>.<n>` (in an endnote), counted from 1 as Word counts.
import { changedWords, checkUnchanged, editText, isBibliography, joinPrefs, PLACEHOLDER, PREF, prefPieces, scanStale, typedEdits, WordActionError } from "./client.mjs";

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
  set("Off");
  let done;
  try {
    done = await work((on) => set(on ? (mode === "Off" ? "TrackAll" : mode) : "Off"));
  } catch (error) {
    // Word may have stopped before the end of a step that turned it on again.
    context.document.changeTrackingMode = mode;
    await context.sync().catch(() => {});
    throw error;
  }
  if (now !== mode) {
    set(mode);
    await context.sync();
  }
  return done;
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

const letters = (text) => text.replace(/[\s\p{C}]/gu, "");

/**
 * What Track Changes says of each citation: the person deleted it, or a part
 * of its text waits to be accepted or rejected. Ibis would write over that
 * part, so such a citation is held as it is. One only inserted whole is not.
 */
async function trackedParts(context, ranges, reload) {
  const texts = ranges.map((range) => ["Current", "Original"].map((version) => range.getReviewedText(version)));
  reloadFields(reload);
  await context.sync();
  const parts = texts.map(([current, original], at) => [reviewed(current), reviewed(original), ranges[at].text]);
  return {
    deleted: parts.map(([current, , text]) => !current && Boolean(text)),
    held: parts.map(([current, original, text]) => Boolean(current)
      && (original ? current !== original : letters(current) !== letters(text))),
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
  const earlier = (range) => notes.map(({ note }) => note.reference.compareLocationWith(range));
  const before = fields.items.map((field) => earlier(field.result));
  const noteBefore = notes.map(({ note }) => earlier(note.reference));
  await context.sync();
  const count = (places) => places.filter(precedes).length;
  const found = [];
  fields.items.forEach((field, index) => {
    found.push({ id: `b${index + 1}`, story: body, key: [count(before[index]), 0, 2 * index + 1, 0], note: 0, field, result: texts(field) });
  });
  notes.forEach(({ kind, index: note, fields: inNote, body }, at) => {
    inNote.items.forEach((field, index) => {
      found.push({ id: `${kind}${note + 1}.${index + 1}`, story: body, key: [count(noteBefore[at]), 1, 2 * index + 1, 0], note: note + 1, field, result: texts(field) });
    });
  });
  // Compare the result, including in notes, without moving Word's selection.
  const places = selection && found.map(({ result }) => result.compareLocationWith(selection));
  await context.sync();
  const caret = places?.findIndex(({ value }) => ["Contains", "ContainsStart", "ContainsEnd", "Equal"].includes(value));
  const selected = found[caret]?.id ?? null;
  found.sort(order);
  // A citation the person deleted is gone, though Word still counts it.
  const cited = found.filter(({ field }) => isZotero(field));
  const { deleted, held } = await trackedParts(context, cited.map(({ result }) => result), writing ? cited : []);
  cited.forEach((entry, at) => { entry.held = held[at]; });
  return {
    caret: selected,
    tracking: context.document.changeTrackingMode ?? "Off",
    prefs: joinPrefs(props.items.map((item) => [item.key, item.value])),
    properties: props,
    fields: cited.filter((_, at) => !deleted[at]),
    all: found,
    body,
    notes: notes.map(({ kind, index, note, body }, at) => ({
      kind, number: index + 1, note, location: count(noteBefore[at]), body, reference: note.reference,
    })),
  };
}

/** The document's Zotero fields and preferences, as `client.mjs` reads them. */
export async function read(context) {
  return snapshot(await locate(context));
}

function snapshot(found) {
  return {
    prefs: found.prefs,
    fields: found.fields.map(({ id, field, note, result, held }) => ({ id, code: field.code, text: result.text, note, ...(held ? { held } : {}) })),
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

// Direct formatting is lost even when every run has it. Deleted text
// may occupy no visible characters, so a revision makes offsets unsafe.
function localFormatting(xml, text) {
  if (/<w:(?:ins|del|delText|moveFrom|moveTo|rPrChange)\b/.test(xml)) return "revised";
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
async function locateTyped(context, ask, writing = false, preview, original) {
  const found = await locate(context);
  const paragraphs = found.body.paragraphs;
  paragraphs.load("items/text");
  await context.sync();
  const texts = paragraphs.items.map(({ text }) => text);
  const citations = await ask(texts, found.prefs);
  const controls = !preview && found.body.getContentControls();
  if (controls) controls.load("items/cannotEdit,items/cannotDelete");
  const hits = citations.map(({ paragraph, cite }) => {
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
  if (writing) reloadFields(found.fields);
  await context.sync();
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

export async function apply(context, original, answer) {
  const found = await locate(context, null, true);
  checkUnchanged(snapshot(found), original);
  return writeAll(context, found, original, answer, []);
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
  for (const edit of answer.edits) {
    if (newById.has(edit.id)) continue;
    const entry = byId.get(edit.id);
    if (!entry || entry.field.code !== edit.expect || entry.result.text !== texts.get(edit.id)) {
      throw new WordActionError("actionDocumentChanged");
    }
  }
  beginWrite?.();
  await untracked(context, found.tracking,
    (track) => writeEdits(context, found, answer, byId, newById, decided, track));
  return { written: answer.edits.length, kept: answer.kept, ...(answer.warning ? { warning: answer.warning } : {}), ...(tracked ? { tracked } : {}) };
}

async function writeEdits(context, found, answer, byId, newById, decided, track) {
  for (const edit of answer.edits) {
    const replacement = newById.get(edit.id);
    track(Boolean(replacement) && found.tracking !== "Off");
    if (replacement) {
      const { range, newNote, font } = replacement;
      if (replacement.caret) {
        const { field, note } = placeSteps(range, replacement.paragraph, replacement.steps, font);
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
    entry.field.code = edit.code;
    entry.field.showCodes = false;
    if (edit.code_only) continue;
    write(entry.field, edit);
  }
  // Word's Undo does not bring the preferences back, so each citation says what it is written in.
  if (answer.prefs !== found.prefs) writePrefs(found, answer.prefs);
  // On again in the same step, so nothing the person types next is missed.
  track(found.tracking !== "Off");
  await context.sync();
}

// Placeholders, or the typed citations a scan found, where they are now.
const protectedPlace = (place) => ["annotated", "revised", "locked"].includes(place);
const relocate = (context, { citations, places }, writing) => citations
  ? locateTyped(context, async () => citations, writing, writing ? undefined : places, places)
  : locateClues(context, writing);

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

export async function sections(context) {
  const found = await locate(context);
  const paragraphs = context.document.body.paragraphs;
  paragraphs.load("items/styleBuiltIn");
  await context.sync();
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
  const caret = found && !bibliography ? locateCaret(found, range) : null;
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

function placeSteps(range, paragraph, steps, font) {
  const titled = [];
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
        titled.push({ paragraph: made, text: step.text, style: made.styleBuiltIn });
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
        field = note ? newField(note.body.getRange("Start"), "Start", step.code)
          : space ? newField(space, "After", step.code, font) : newField(range, "End", step.code, font);
        break;
    }
  }
  return { field, note, space, titled };
}

// Treat the caret as a zero-width clue. This uses the same document order
// and footnote numbering as Cite All without placing a temporary field.
async function insertCitation(context, placement, target, original, notes, format, beginWrite) {
  const found = await locate(context);
  checkUnchanged(snapshot(found), original);
  const { range } = target;
  const position = locateCaret(found, range);
  const [font] = await ownFonts(context, [range], true);
  const caret = position();
  const ordered = plan(found, [caret], [{ index: 0 }], notes);
  const [replacement] = ordered.replacements;
  const answer = await format(ordered, replacement.id);
  const edit = answer.edits.find((edit) => edit.id === replacement.id && edit.expect === PLACEHOLDER);
  if (!edit) throw new WordActionError("actionFieldMissing");
  const { found: current, range: currentRange, paragraph, steps, caret: currentCaret } = await readyToInsert(context, placement, target, original,
    { kind: "citation", code: edit.code, footnote: notes, raised: Boolean(answer.raised) });
  if (caret.footnotes !== currentCaret.footnotes || caret.key.some((part, at) => part !== currentCaret.key[at])) {
    throw new WordActionError("actionDocumentChanged");
  }
  Object.assign(replacement, { range: currentRange, paragraph, steps, font: notes ? undefined : font });
  return writeAll(context, current, original, answer, ordered.replacements, beginWrite);
}

/** Put the bibliography's placeholder at the verified selection. */
async function placeholder(context, placement, insert, target, original, beginWrite) {
  const { range, paragraph, steps } = await readyToInsert(context, placement, target, original, insert);
  beginWrite();
  const { field, note, space, titled } = placeSteps(range, paragraph, steps);
  await context.sync();
  const found = (await locate(context)).fields.filter((entry) => entry.field.code === insert.code);
  const places = found.map((entry) => entry.result.compareLocationWith(field.result));
  await context.sync();
  const at = places.findIndex((place) => place.value === "Equal");
  if (at < 0) throw new WordActionError("actionFieldMissing");
  return { id: found[at].id, made: { field, note, space, code: insert.code, titled } };
}

/** Take away a placeholder Ibis made, and its footnote, if it still holds only the empty field. */
export async function remove(context, made) {
  made.field.load("code");
  made.field.result.load("text");
  made.note?.body.load("text");
  context.document.load("changeTrackingMode");
  for (const { paragraph } of made.titled) paragraph.load("text,styleBuiltIn");
  await context.sync();
  if (made.field.code !== made.code || made.field.result.text !== "") return;
  // A note's text starts with its reference mark.
  const alone = made.note && made.note.body.text.replace(/^[\s\u0002]+/, "").trim() === made.field.result.text.trim();
  await untracked(context, context.document.changeTrackingMode ?? "Off", async () => {
    (alone ? made.note : made.field).delete();
    made.space?.delete();
    for (const { paragraph, text, style } of made.titled) {
      if (paragraph.text.trim() === text.trim() && paragraph.styleBuiltIn === style) paragraph.delete();
    }
    await context.sync();
  });
}

// The end of what precedes a place is enough for the engine to space it.
const ending = (text) => Array.from(text).slice(-2).join("");
// The paragraph up to `end`.
const upTo = (place, end) => place.paragraphs.getFirst().getRange("Start").expandTo(end);

const footnotesBefore = ({ notes }, { key: [at] }) => notes.filter(({ kind, location }) => kind === "n" && location < at).length;

/**
 * What stands around the citations a restyle would move, in document order:
 * each in the text, or those of one note together with what else it says.
 */
async function measure(context, notes, ids, original) {
  const found = await locate(context);
  checkUnchanged(snapshot(found), original);
  const selected = new Set(ids);
  const moving = found.fields.filter((entry) => selected.has(entry.id));
  const items = [];
  if (notes) {
    for (const entry of moving) {
      // The result starts inside the field, but the selection stops before it.
      entry.field.select("Start");
      const start = context.document.getSelection();
      const before = upTo(start, start);
      before.load("text");
      await context.sync();
      const notes_before = footnotesBefore(found, entry);
      items.push({ entries: [entry], place: { ids: [entry.id], before: ending(before.text), notes_before } });
    }
    return items;
  }
  for (const holder of found.notes) {
    const entries = moving.filter((entry) => entry.story === holder.body);
    if (!entries.length) continue;
    holder.body.load("text");
    const pictures = holder.body.inlinePictures;
    pictures.load("items");
    const before = upTo(holder.reference, holder.reference.getRange("Start"));
    before.load("text");
    items.push({ holder, entries, before, pictures });
  }
  await context.sync();
  for (const item of items) {
    // Taking each result out once leaves exactly the characters around them,
    // even when the prose repeats a citation's text.
    let outside = item.holder.body.text;
    for (const { result } of item.entries) outside = outside.replace(result.text, () => "");
    const others = found.all.filter((entry) => entry.story === item.holder.body).length !== item.entries.length;
    item.place = {
      ids: item.entries.map(({ id }) => id), before: ending(item.before.text), notes_before: footnotesBefore(found, item.entries[0]),
      outside: others || item.pictures.items.length ? null : outside,
    };
  }
  return items.sort((a, b) => order(a.entries[0], b.entries[0]));
}

/** Carry out the engine's steps for the places as they were measured. */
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

/** The visible runs of a range's Open XML, each with its own look. */
export function styledRuns(xml) {
  return textRuns(xml).map(({ text, look }) => {
    const value = (name) => look.match(new RegExp(`<w:${name}(?=[\\s/>])(?:\\s+w:val="([^"]*)")?[^>]*>`));
    const on = (name) => {
      const found = value(name);
      return Boolean(found) && !["0", "false", "off", "none"].includes(found[1]);
    };
    return {
      text,
      italic: on("i"),
      bold: on("b"),
      underline: on("u"),
      small_caps: on("smallCaps"),
      script: value("vertAlign")?.[1],
    };
  });
}

async function convert(context, steps, measured, original, kept) {
  const ids = measured.items.flatMap(({ entries }) => entries.map(({ id }) => id));
  const items = await measure(context, measured.notes, ids, original);
  const places = (list) => JSON.stringify(list.map(({ place }) => place));
  if (places(items) !== places(measured.items)) throw new WordActionError("actionDocumentChanged");
  const byId = new Map(items.flatMap((item) => item.entries.map((entry) => [entry.id, { ...item, entry }])));
  // Whether the mark right before a step's note is the next step's.
  const adjoins = (step, next) => {
    const [{ place, entry }, other] = [step, next].map((one) => byId.get(one?.citations[0].id));
    return other && place.before.endsWith("\u0002") && entry.key[0] === other.entry.key[0] + 1;
  };
  const looks = new Map([...kept].filter((id) => byId.has(id))
    .map((id) => [id, byId.get(id).entry.result.getOoxml()]));
  if (looks.size) await context.sync();
  const show = (target, id, { text }) => {
    const runs = styledRuns(looks.get(id)?.value ?? "");
    // Only the text the check above saw goes in.
    if (runs.map((run) => run.text).join("") !== text) target.insertText(text, "Replace");
    else runs.forEach((run, index) => style(target.insertText(run.text, index ? "End" : "Replace"), run));
  };
  // Off only from here: what the person types while Ibis reads stays tracked.
  await untracked(context, measured.tracking, (track) => move(context, steps, byId, adjoins, measured.inserted, show, track));
}

async function move(context, steps, byId, adjoins, inserted, show, track) {
  let owed = null;
  for (const [index, step] of steps.entries()) {
    if (step.step === "to-note") {
      const { field, result } = byId.get(step.id).entry;
      track(inserted.has(step.id));
      const { code } = field;
      field.select("Start");
      const start = context.document.getSelection();
      const gaps = step.remove ? upTo(start, start).search(step.remove) : null;
      gaps?.load("items");
      await context.sync();
      field.select("End");
      const note = context.document.getSelection().insertFootnote("");
      show(newField(note.body.getRange("Start"), "Start", code).result, step.id, result);
      track(false);
      field.delete();
      gaps?.items.at(-1).delete();
    } else {
      const { holder, before } = byId.get(step.citations[0].id);
      // The note goes first: Word takes text put next to the reference mark
      // into the mark, and would delete it with the note.
      holder.note.delete();
      const own = inserted.has(step.citations[0].id);
      track(own);
      // So the space after a mark that goes next waits until it is gone.
      const waits = adjoins(step, steps[index + 1]);
      // Each piece goes after the one before it.
      let [at, where] = [before, "End"];
      for (const [place, citation] of step.citations.entries()) {
        const { field: { code }, result } = byId.get(citation.id).entry;
        if (citation.before && (place || !waits)) {
          [at, where] = [at.insertText(citation.before, where), "After"];
        }
        const { placed, field } = placeField(at, where, code);
        show(field.result, citation.id, result);
        [at, where] = [placed, "After"];
      }
      if (owed) {
        track(owed.own);
        at.insertText(owed.before, where);
      }
      owed = waits && step.citations[0].before ? { before: step.citations[0].before, own } : null;
      track(false);
    }
    await context.sync();
  }
}

/** The document side for `client.mjs`, inside one `Word.run`. */
export function document(context, placement) {
  const placed = new Map();
  let measured;
  return {
    app: "word",
    halfway: "actionHalfway",
    read: async ({ selection } = {}) => {
      if (!selection) return read(context);
      const found = await locate(context, context.document.getSelection());
      return { ...snapshot(found), caret: found.caret };
    },
    captureInsertion: (bibliography) => captureInsertion(context, bibliography),
    insertCitation: (...args) => insertCitation(context, placement, ...args),
    async apply(original, answer) {
      const made = [...placed].find(([id]) => answer.edits.some((edit) => edit.id === id));
      if (!made) return apply(context, original, answer);
      const [id, { field, code }] = made;
      const found = await locate(context);
      const entry = found.fields.find((entry) => entry.id === id);
      const same = entry?.result.compareLocationWith(field.result);
      reloadFields(found.fields);
      field.load("code");
      field.result.load("text");
      await context.sync();
      if (same?.value !== "Equal" || field.code !== code || field.result.text !== "") {
        throw new WordActionError("actionPlaceholderChanged");
      }
      checkUnchanged(snapshot(found), original);
      field.select("End");
      return writeAll(context, found, original, answer, []);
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
    /** What the style would write for `selected`, with nothing written. */
    async tryClues(scan, selected, notes, format) {
      const current = await relocate(context, scan);
      if (current.revision !== scan.revision) throw scanStale(scan);
      return format(plan(current.found, current.clues, selected, notes));
    },
    async replaceClues(scan, selected, notes, format) {
      const current = await relocate(context, scan);
      const check = ({ revision }) => {
        if (revision !== scan.revision) throw scanStale(scan);
      };
      check(current);
      const ordered = plan(current.found, current.clues, selected, notes);
      const answer = await format(ordered);
      // The library may have changed since the preview. Check the very
      // edits we will write before queuing any changes in Word.
      if (scan.citations) {
        const changes = changedWords(selected, typedEdits(selected, answer, scan), scan.count ?? 0);
        if (changes) return changes;
      }
      const fonts = await ownFonts(context, selected.map(({ index }) => current.clues[index].range));
      const now = await relocate(context, scan, true);
      check(now);
      if (scan.citations) {
        const skipped = selected.filter(({ index }) => protectedPlace(now.places[index]));
        if (skipped.length) return { skipped: skipped.map(({ index }) => index) };
      }
      const ready = plan(now.found, now.clues, selected, notes);
      if (!ready.replacements.every(({ id }) => answer.edits.some((edit) => edit.id === id && edit.expect === PLACEHOLDER))) {
        throw new WordActionError("actionCluesNotFormatted");
      }
      ready.replacements.forEach((replacement, at) => Object.assign(replacement, { font: fonts[at] }));
      let started = false;
      try {
        return await writeAll(context, now.found, snapshot(now.found), answer, ready.replacements, () => { started = true; });
      } catch (error) {
        if (!scan.citations || !started) throw error;
        return { partial: true };
      }
    },
    async placeholder(insert, target, original, beginWrite) {
      const { id, made } = await placeholder(context, placement, insert, target, original, beginWrite);
      placed.set(id, made);
      return id;
    },
    remove: (id) => (placed.has(id) ? remove(context, placed.get(id)) : undefined),
    // Citations and bibliographies become their text, and the document
    // forgets its citation preferences, as Zotero's Unlink Citations does.
    async unlink(original) {
      const found = await locate(context);
      checkUnchanged(snapshot(found), original);
      await untracked(context, found.tracking, async () => {
        for (const { field } of found.fields) field.unlink();
        for (const item of found.properties.items) if (item.key.startsWith(PREF)) item.delete();
        await context.sync();
      });
      return found.fields.length;
    },
    async places(notes, ids, original) {
      const items = await measure(context, notes, ids, original);
      const entries = items.flatMap((item) => item.entries);
      // One the person put in under Track Changes stays theirs to reject.
      const inserted = await missingFrom(context, "Original", entries.map(({ result }) => result));
      context.document.load("changeTrackingMode");
      await context.sync();
      measured = { notes, items, tracking: context.document.changeTrackingMode ?? "Off", inserted: new Set(entries.filter((_, at) => inserted[at]).map(({ id }) => id)) };
      return items.map(({ place }) => place);
    },
    convert: (steps, original, kept) => convert(context, steps, measured, original, kept),
    sections: () => sections(context),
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
      beginWrite();
      const typed = range.insertText(prefix + text, "End");
      typed.select("End");
      await context.sync();
      return {
        async remove() {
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
 * The document side for `client.mjs` in PowerPoint or Excel; `rows` puts a
 * reference list in one cell per entry. `around` gives the text before the
 * cursor, the text a citation goes after in the same place (a cell's own),
 * and, where the text before the cursor is not known, `settle`, which spaces
 * a citation once it is in.
 */
export function textDocument(office, { rows = false, nowhere, unsaved, around = async () => ({ before: "", keep: "" }) }) {
  const settings = office.context.document.settings;
  const stored = () => structuredClone(settings.get(LEDGER) ?? { prefs: null, fields: [] });
  const pending = [];
  let before = "";
  const read = async () => {
    const { prefs, fields } = stored();
    return { prefs, fields: [...fields, ...pending] };
  };
  const call = (failure, method, ...args) => new Promise((resolve, reject) => method(...args, (result) => {
    if (result.status === office.AsyncResultStatus.Succeeded) resolve(result.value);
    else reject(new Error(failure));
  }));
  const put = (value, coercionType) => call(nowhere,
    office.context.document.setSelectedDataAsync.bind(office.context.document), value, { coercionType });
  async function type(text, beginWrite = () => {}) {
    const at = await around();
    beginWrite();
    const joined = `${at.keep}${spaceAfter(at.before) ? " " : ""}${text}`;
    // As text, Excel would split one cell at its line breaks and tabs.
    await (at.single ? put([[joined]], office.CoercionType.Matrix) : put(joined, office.CoercionType.Text));
    await at.settle?.(text);
  }
  return {
    app: "word",
    type,
    read,
    async placeholder({ code }) {
      const id = `t${stored().fields.length + pending.length + 1}`;
      pending.push({ id, code, text: "", note: 0 });
      return id;
    },
    async remove(id) {
      const at = pending.findIndex((field) => field.id === id);
      if (at >= 0) pending.splice(at, 1);
    },
    async apply(snapshot, answer, beginWrite) {
      checkUnchanged(await read(), snapshot);
      const edits = new Map(answer.edits.map((edit) => [edit.id, edit]));
      const ledger = stored();
      ledger.prefs = answer.prefs;
      ledger.fields = ledger.fields.map((field) => {
        const edit = edits.get(field.id);
        return edit ? { ...field, code: edit.code, text: edit.code_only ? field.text : editText(edit) } : field;
      });
      for (const field of pending) {
        const edit = edits.get(field.id);
        if (!edit) continue;
        const lines = edit.paragraphs.map((runs) => runs.map((run) => run.text).join(""));
        if (isBibliography(edit)) {
          if (rows) await put(lines.map((line) => [line]), office.CoercionType.Matrix);
          else {
            const at = await around();
            await put(lines.join("\n"), office.CoercionType.Text);
            await at.settle?.(lines.join("\n"), { space: false });
          }
          continue;
        }
        const text = lines.join("\n");
        await type(before ? `${before} ${text}` : text, beginWrite);
        ledger.fields.push({ id: field.id, code: edit.code, text, note: 0 });
      }
      pending.length = 0;
      settings.set(LEDGER, ledger);
      await call(unsaved, settings.saveAsync.bind(settings));
      return { written: answer.edits.length, kept: answer.kept };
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
    sections: async () => ({ headings: [], under: [] }),
    reveal: async () => false,
  };
}
