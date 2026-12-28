// SPDX-License-Identifier: MIT
// What every Word and Writer client does: read the document's
// Zotero fields, ask Ibis's `fields` method what to write, and write it. A
// client supplies the document side (`doc`) and the way to reach Ibis (`ibis`);
// both may answer with promises.

import english from "./action-errors.generated.mjs";
import { deadlineMs } from "./deadlines.generated.mjs";

export class TimedOut extends Error {
  constructor(message) {
    super(message);
    this.name = "TimedOut";
    this.code = "timed-out";
  }
}

/** The response body belongs to the turn too. Abort a stalled fetch even
 * when the server sent headers or trickles out the JSON one byte at a time. */
export async function engineCall(method, params, send, unavailable, budget) {
  const name = method === "picker" ? params.frame?.method ?? "picker/deliver"
    : ["field-review", "disconnect"].includes(method) ? "fields" : method;
  const ms = budget ?? deadlineMs[name];
  if (ms === undefined) throw new Error(unavailable);
  if (ms <= 0) throw new TimedOut(unavailable);
  const until = performance.now() + ms;
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), ms);
  try {
    const response = await send(abort.signal);
    const answer = await response.json();
    return { response, answer };
  } finally {
    clearTimeout(timer);
    if (abort.signal.aborted || performance.now() >= until) throw new TimedOut(unavailable);
  }
}

/** Failures the pane words from its catalogue and the desktop scripts print in English. */
export class WordActionError extends Error {
  constructor(word, values = {}, options) {
    super(english[word].replace(/\{(\w+)\}/g, (_, name) => values[name]), options);
    this.word = word;
    this.values = values;
  }
}

export const PLACEHOLDER = " ADDIN ZOTERO_ITEM CSL_CITATION {} ";
export const BIBLIOGRAPHY = ' ADDIN ZOTERO_BIBL {"uncited":[],"omitted":[],"custom":[]} CSL_BIBLIOGRAPHY ';
export const PREF = "ZOTERO_PREF_";
export const PREF_PIECE = 255;

/** Preferences stored in pieces, as Zotero stores them: `[[name, value], …]`. */
export function prefPieces(prefs) {
  const pieces = [];
  let piece = "";
  for (const character of prefs) {
    if (piece.length + character.length > PREF_PIECE) {
      pieces.push([`${PREF}${pieces.length + 1}`, piece]);
      piece = "";
    }
    piece += character;
  }
  if (piece) pieces.push([`${PREF}${pieces.length + 1}`, piece]);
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

/** The desktop adapters' field order, with notes placed at their references. */
export function desktopSnapshot(name, properties, fields) {
  // Fields in one note have the same position and arrive in Word's order.
  fields.sort((a, b) => a.at - b.at);
  return { name, prefs: joinPrefs(properties), fields: fields.map(({ at, ...field }) => field) };
}

function desktopEdit(edit, oldText) {
  const spans = [];
  let offset = 0;
  edit.paragraphs.forEach((runs, index) => {
    if (index) offset += 1;
    for (const run of runs) {
      const flags = [run.italic && "i", run.bold && "b", run.small_caps && "c", run.underline && "u",
        run.script === "superscript" && "p", run.script === "subscript" && "s"].filter(Boolean).join("");
      const end = offset + run.text.length;
      if (flags && end > offset) spans.push([offset, end, flags]);
      offset = end;
    }
  });
  return {
    id: edit.id, expect: edit.expect, oldText, code: edit.code,
    text: edit.code_only ? "" : editText(edit), spans,
    indent: edit.indent, codeOnly: edit.code_only,
  };
}

/** Ask `ibis call fields` with the given library options. */
export const fields = (command, options, params) => call(command, options, "fields", params);

/** One engine method through `ibis call`. */
export async function call(command, options, method, params) {
  // The Office task pane loads this module in a browser.
  const { execFile } = await import("node:child_process");
  const { promisify } = await import("node:util");
  let out;
  try {
    const request = promisify(execFile)(command, ["call", method, "--stdin", "--json", ...options], {
      encoding: "utf8",
      maxBuffer: 64 << 20,
      timeout: deadlineMs[method],
      killSignal: "SIGKILL",
    });
    request.child.stdin.on("error", () => {}); // Early exit is reported by execFile.
    request.child.stdin.end(JSON.stringify(params));
    out = (await request).stdout;
  } catch (failure) {
    if (failure.killed) throw new TimedOut(english.actionEngineUnavailable);
    if (!failure.stdout) throw new WordActionError("actionEngineUnavailable");
    out = failure.stdout;
  }
  let answer;
  try {
    answer = JSON.parse(out);
  } catch {
    throw new WordActionError("actionEngineInvalidReply");
  }
  if (!answer.ok) throw new WordActionError("actionEngineFailed", { reason: answer.error?.code ?? "unknown" });
  return answer.data;
}

/** Desktop options precede `--`, library options follow it. */
export async function desktopArgs(extra = {}) {
  const { parseArgs } = await import("node:util");
  const split = process.argv.indexOf("--");
  const own = split < 0 ? process.argv.slice(2) : process.argv.slice(2, split);
  const options = split < 0 ? [] : process.argv.slice(split + 1);
  const { positionals: [command = "refresh"], values } = parseArgs({
    args: own,
    allowPositionals: true,
    options: { style: { type: "string" }, key: { type: "string" }, page: { type: "string" }, field: { type: "string" }, ...extra },
  });
  return { command, values, options };
}

/**
 * Real Word checks use the native CLI for insertion and refresh. The adapter
 * still supports reading fields and replacing one existing citation.
 */
export async function desktop(adapter) {
  try {
    const { command, values, options } = await desktopArgs();
    if (command === "read") {
      console.log(JSON.stringify(adapter.read(), null, 1));
      return;
    }
    const ibis = process.env.IBIS || "ibis";
    if (["insert", "bibliography", "refresh"].includes(command)) {
      const { spawnSync } = await import("node:child_process");
      const args = ["word", command, "--json", ...options];
      if (values.style) args.push("--style", values.style);
      if (command === "insert") {
        if (!values.key) throw new WordActionError("actionNeedKey");
        const locator = page(values.page);
        if (locator) args.push("--page", locator.value);
        args.push("--", values.key);
      }
      const launched = spawnSync(ibis, args, { stdio: "inherit", windowsHide: true });
      if (launched.error) throw new WordActionError("actionEngineUnavailable");
      process.exitCode = launched.status ?? 1;
      return;
    }
    if (command !== "edit" && command !== "return-docs") throw new WordActionError("actionUnknownCommand", { command });
    let name = null;
    const doc = {
      read() {
        const snapshot = adapter.read();
        name ??= snapshot.name;
        if (snapshot.name !== name) throw new WordActionError("actionDocumentSwitched");
        return snapshot;
      },
      apply(snapshot, answer) {
        const prefs = answer.prefs === snapshot.prefs ? null : prefPieces(answer.prefs);
        const texts = new Map(snapshot.fields.map(({ id, text }) => [id, text]));
        const edits = answer.edits.map((edit) => desktopEdit(edit, texts.get(edit.id) ?? ""));
        const changed = prefs || edits.length ? adapter.write(name, prefs, edits) : [];
        return { written: edits.length - changed.length, changed, kept: answer.kept };
      },
    };
    const call = params => fields(ibis, options, params);
    if (command === "return-docs") {
      const { readFileSync } = await import("node:fs");
      let data;
      try { data = JSON.parse(readFileSync(0, "utf8")); }
      catch { throw new WordActionError("actionEngineInvalidReply"); }
      console.log(JSON.stringify(await returnToWord(doc, data, call)));
    } else console.log(JSON.stringify(await run(command, values, doc, call)));
  } catch (failure) {
    console.error(failure.message);
    process.exitCode = 1;
  }
}

export async function returnToWord(doc, data, ibis) {
  const original = await doc.read();
  const reject = () => { throw new WordActionError("actionDocumentChanged"); };
  if (data?.source !== await wordSource(original) || !data.prefs ||
      !original.fields.length || data.fields?.length !== original.fields.length) reject();
  const fields = original.fields.map((field, i) => {
    const next = data.fields[i];
    if (field.note !== next.note || isBibliography(field) !== isBibliography(next)) reject();
    if (!isBibliography(field)) {
      const id = citationData(field)?.citationID;
      if (!id || id !== citationData(next)?.citationID) reject();
    }
    return { ...next, id: field.id };
  });
  const answer = await ask(ibis, request("word", { fields, prefs: data.prefs }));
  if (answer.edits.length !== fields.length) reject();
  for (const edit of answer.edits) {
    const field = original.fields.find(f => f.id === edit.id);
    if (!field || (edit.code_only && edit.text !== field.text)) reject();
    edit.expect = field.code;
  }
  return store(doc, original, answer);
}

// Bind the file exchange to the original Word document and its exact fields.
// Only the digest travels with the copy, never the local document name.
export async function wordSource({ name, prefs, fields }) {
  const bytes = new TextEncoder().encode(JSON.stringify([name, prefs,
    fields.map(({ id, code, text, note }) => [id, code, text, note])]));
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(hash), n => n.toString(16).padStart(2, "0")).join("");
}

function cite(values) {
  if (values.references) {
    return values.references.map(({ id, record, locator, prefix, suffix, suppressAuthor }) => ({
      item: { by: "id", value: id },
      // An unsaved lookup carries its CSL-JSON record.
      ...(record ? { record } : {}),
      locator: locator ?? null,
      prefix: prefix ?? "",
      suffix: suffix ?? "",
      suppress_author: Boolean(suppressAuthor),
    }));
  }
  if (values.item) return [{ item: { by: "id", value: values.item }, locator: page(values.page) }];
  if (!values.key) throw new WordActionError("actionNeedKey");
  return [{
    item: { by: "key", value: values.key },
    ...(values.page ? { locator: { term: "page", value: values.page } } : {}),
  }];
}

function page(value) {
  return value?.trim() ? { term: "page", value: value.trim() } : null;
}

/** The CSL style ID a document's preferences name, or null for a document without one. */
export function documentStyle({ prefs }) {
  const local = /<style\s[^>]*\bibisStyle="(custom-[a-f0-9]{32})"/.exec(prefs ?? "")?.[1];
  const id = /<style\s[^>]*\bid="([^"]+)"/.exec(prefs ?? "")?.[1];
  if (local && id && /<style\s[^>]*\bibisSource="([^"]+)"/.exec(prefs)?.[1] === id) return local;
  return id ? id.replace(/^https?:\/\/www\.zotero\.org\/styles\//, "") : null;
}

/**
 * The document's preferences, its citations, as `citations` lists them, and its first
 * bibliography field with its id, or null when it has none.
 */
export async function survey(doc) {
  const { prefs, fields, others, caret, sections } = await doc.read({ selection: true });
  const bibliography = fields.find(isBibliography);
  return { caret, prefs, empty: !fields.length, citations: listCitations(fields), bibliography: bibliography?.id ?? null, list: bibliography ?? null, others: others ?? {}, sections };
}

/** Whether a document without a field had citations until Writer saved it. */
export async function citationsLost({ prefs, empty }, ibis) {
  if (!empty || !prefs) return false;
  return Boolean((await ibis(request("word", { prefs, fields: [] }))).lost);
}

export function isBibliography({ code }) {
  return code.trimStart().replace(/^ADDIN /, "").startsWith("ZOTERO_BIBL ");
}

export async function citations(doc) {
  return listCitations((await doc.read()).fields);
}

/**
 * One cited work's identity, the same however its citations spell it: Ibis's
 * own reference id, then its DOI, then the Zotero URI it came with, and only
 * then its title and year.
 */
export function workKey({ reference, uri, csl }) {
  if (reference) return reference;
  const doi = typeof csl?.DOI === "string" && csl.DOI.trim().toLowerCase().replace(/^https?:\/\/(dx\.)?doi\.org\//, "");
  if (doi) return `doi:${doi}`;
  if (uri) return uri;
  const title = typeof csl?.title === "string" ? csl.title.trim().toLowerCase() : "";
  if (title) return `${title}\u0000${csl.issued?.["date-parts"]?.[0]?.[0] ?? ""}`;
  // A letter or a dataset can have no title; its whole record tells it apart.
  return csl ? JSON.stringify(csl) : null;
}

/** A citation's references as they are, with this place in the source for one of them. */
export function located({ items }, index, locator) {
  const { locator: value, label: term } = items[index];
  return items.map((_, at) => ({ kept: at === index
    ? { index: at, was: value ? { locator: { term, value } } : {}, now: locator ? { locator } : {} }
    : { index: at, was: {}, now: {} } }));
}

function listCitations(fields) {
  return fields.filter(({ code }) => code.trimStart().replace(/^ADDIN /, "").startsWith("ZOTERO_ITEM CSL_CITATION "))
    .map((field) => {
      const data = citationData(field);
      const cited = Array.isArray(data?.citationItems) ? data.citationItems : [];
      const damaged = !cited.length;
      // What it cited is lost: one empty place, to be swapped for the right reference.
      const items = (damaged ? [null] : cited).map((item) => ({
        title: typeof item?.itemData?.title === "string" ? item.itemData.title : undefined,
        reference: typeof item?.id === "string" && /^urn:ibis:[a-f0-9]{64}$/.test(item.id)
          ? item.id.replace("urn:ibis:", "id:") : undefined,
        uri: Array.isArray(item?.uris) && typeof item.uris[0] === "string" ? item.uris[0] : undefined,
        csl: item?.itemData && typeof item.itemData === "object" && !Array.isArray(item.itemData) ? item.itemData : undefined,
        locator: ["string", "number"].includes(typeof item?.locator) ? item.locator : "",
        label: typeof item?.label === "string" ? item.label.trim().replaceAll(" ", "-") : "page",
        prefix: typeof item?.prefix === "string" ? item.prefix : "",
        suffix: typeof item?.suffix === "string" ? item.suffix : "",
        suppressAuthor: item?.["suppress-author"] === true,
        missing: !item?.itemData || typeof item.itemData !== "object" || Array.isArray(item.itemData),
      }));
      return { ...field, items, damaged, unsorted: data?.properties?.unsorted === true };
    });
}

// Letters that no decomposition turns into plain ones.
const LETTERS = { Ø: "O", ø: "o", Æ: "AE", æ: "ae", Œ: "OE", œ: "oe", ß: "ss", Ł: "L", ł: "l", Đ: "D", đ: "d", Þ: "Th", þ: "th" };

/**
 * The works a document cites, once each in order of first citation, as
 * CSL-JSON an export can take: each with an `id` and a citation key, made
 * from its first author and year when the document has none.
 */
export function citedRecords(listed) {
  const works = new Map();
  for (const item of listed.flatMap((citation) => citation.items)) {
    const { csl } = item;
    if (!csl) continue;
    const key = workKey(item);
    if (!works.has(key)) works.set(key, { csl, year: csl.issued?.["date-parts"]?.[0]?.[0] ?? "" });
  }
  const used = new Set();
  return [...works.values()].map(({ csl, year }) => {
    const author = csl.author?.[0];
    const name = String(author?.family ?? author?.literal ?? csl.title ?? "")
      .replace(/[ØøÆæŒœßŁłĐđÞþ]/g, (letter) => LETTERS[letter]).normalize("NFKD")
      .replace(/[^A-Za-z0-9]/g, "").toLowerCase().slice(0, 24) || "work";
    let key = typeof csl["citation-key"] === "string" && csl["citation-key"] ? csl["citation-key"] : `${name}${year}`;
    for (let suffix = 0; used.has(key); suffix += 1) key = `${name}${year}${String.fromCharCode(97 + suffix)}`;
    used.add(key);
    return { ...csl, id: key, "citation-key": key, type: typeof csl.type === "string" ? csl.type : "document" };
  });
}

function citationData(field) {
  const marker = " CSL_CITATION ";
  try {
    return JSON.parse(field.code.slice(field.code.indexOf(marker) + marker.length));
  } catch {
    // A damaged field can still be shown by its visible text.
    return null;
  }
}

function request(app, snapshot, style, set = {}) {
  return {
    app,
    prefs: snapshot.prefs,
    ...style,
    fields: snapshot.fields.map(({ id, code, text, note, fixed, held }) => ({
      id, code, text, note, ...(fixed ? { fixed } : {}), ...(held ? { held } : {}), ...(/^e\d+\./.test(id) ? { endnote: true } : {}), ...(set[id] ? { set: set[id] } : {}),
    })),
  };
}

const clipped = (text = "") => text.length > 80 ? `${text.slice(0, 79)}…` : text;

async function ask(ibis, params) {
  const result = await ibis(params);
  // The reason is one of Ibis's fixed codes; the rest can quote the document.
  if (result.outcome !== "refreshed") {
    if (result.reason === "damaged") throw new Error(result.detail.message);
    const reason = String(result.reason ?? "unknown").replace(/[^a-z-]/g, "");
    if (reason === "unknown-style") throw new WordActionError("actionFieldsRefused", { reason, style: result.detail });
    // Which citation stopped it: the engine says its field, the document shows its text.
    const id = result.detail?.field ?? result.detail;
    const field = params.fields.find((field) => field.id === id);
    throw new WordActionError("actionFieldsRefused", field ? { reason, field: id, citation: clipped(field.text) } : { reason });
  }
  return result;
}

/** Whether the document still holds what `snapshot` read: every field, in order, and the preferences. */
function unchanged(now, snapshot) {
  const shape = ({ prefs, fields }) => JSON.stringify([prefs,
    fields.map(({ id, code, text, note, held, inserted }) => [id, code, text, note, Boolean(held), Boolean(inserted)])]);
  return shape(now) === shape(snapshot);
}

export function checkUnchanged(now, snapshot) {
  if (!unchanged(now, snapshot)) throw new WordActionError("actionDocumentChanged");
}

// An answer covers the whole document as read, so it is written only into
// that document: a change anywhere meanwhile leaves everything as it is.
async function store(doc, snapshot, answer, beginWrite) {
  checkUnchanged(await doc.read(), snapshot);
  const result = await whole(doc, snapshot, () => doc.apply(snapshot, answer, beginWrite));
  return reportChanges(result, snapshot, answer);
}

function reportChanges(result, snapshot, answer) {
  for (const kept of result.kept ?? []) {
    if (!kept.correction) continue;
    const field = snapshot.fields.find(({ id }) => id === kept.id);
    const code = answer.edits.find(({ id }) => id === kept.id)?.code ?? field.code;
    kept.original = { ...field, code, unsorted: kept.correction.correct.unsorted };
  }
  if (answer.style_back) result.styleBack = answer.style_back;
  if (answer.stale) result.stale = answer.stale;
  if (answer.warning) result.warning = answer.warning;
  if (answer.unresolved) result.unresolved = answer.unresolved;
  if (listKept(snapshot, answer)) result.listKept = true;
  if (answer.outdated) result.outdated = true;
  if (answer.unprinted?.length) result.unprinted = true;
  const damaged = snapshot.fields.find(({ id }) => id === answer.damaged?.[0]);
  if (damaged) result.damaged = clipped(damaged.text);
  return result;
}

// A change that fails after it began: a document that still is as it was gives
// the reason, and one that holds a part of the change says how to go back.
// Until it has `begun`, a changed document holds only what a person did.
async function whole(doc, before, change, begun = false) {
  try {
    return await change();
  } catch (error) {
    if (error?.word === "actionTracking" || error?.word === "actionCopiesLeft" || !doc.halfway ||
        error?.unconfirmed || !begun && error?.word === "actionDocumentChanged") throw error;
    const now = await doc.read().catch(() => null);
    throw now && unchanged(now, before) && now.notes === before.notes ? error : new WordActionError(doc.halfway, {}, { cause: error });
  }
}

/** Whether the bibliography stayed as the person changed it, without the works cited since. */
function listKept({ fields }, { kept = [] }) {
  return kept.some(({ id, reason }) => reason === "edited" && fields.some((field) => field.id === id && isBibliography(field)));
}

// A note number counts only its own kind. Check every field, including
// unmoved citations whose notes shifted, before accepting Word's new ids.
function checkPlaces(before, moved, places, steps) {
  const entering = new Map(places.map(({ ids, notes_before }) => [ids[0], notes_before]));
  const moves = new Set(steps.flatMap((step) => (step.citations ?? [step]).map(({ id }) => id)));
  const gone = { n: new Set(), e: new Set() };
  let added = 0;
  const stop = () => { throw new WordActionError("actionHalfway"); };
  if (before.fields.length !== moved.fields.length) stop();
  before.fields.forEach(({ id, note }, index) => {
    let kind = id[0];
    if (moves.has(id)) {
      if (note) {
        gone[kind].add(note);
        kind = "b";
        note = 0;
      } else {
        kind = "n";
        note = entering.get(id) + ++added;
      }
    } else if (note) note += (kind === "n" ? added : 0) - gone[kind].size;
    const field = moved.fields[index];
    if (field.id[0] !== kind || field.note !== note) stop();
  });
  if (moved.notes !== before.notes + added - gone.n.size - gone.e.size) stop();
}

function follow(answer, before, moved, places) {
  if (places) checkPlaces(before, moved, places, answer.steps);
  const said = ({ prefs, fields }) => JSON.stringify([prefs,
    fields.map(({ code, text, held, inserted }) => [code.trim(), text, Boolean(held), Boolean(inserted)])]);
  if (said(before) !== said(moved)) throw new WordActionError("actionDocumentChanged");
  const now = new Map(before.fields.map(({ id }, index) => [id, moved.fields[index]]));
  const renamed = (id) => now.get(id).id;
  const rename = (entry) => ({ ...entry, id: renamed(entry.id) });
  return {
    ...answer,
    edits: answer.edits.map((edit) => ({ ...rename(edit), expect: now.get(edit.id).code })),
    kept: answer.kept?.map(rename),
    damaged: answer.damaged?.map(renamed),
    unprinted: answer.unprinted?.map(renamed),
    move_fields: answer.move_fields?.map(renamed),
    steps: answer.steps.map((step) => step.citations ? { ...step, citations: step.citations.map(rename) } : rename(step)),
  };
}

export function matchesCitation(fields, original) {
  return fields.some(({ id, code, text, held }) => id === original.id && code === original.code && text === original.text
    && Boolean(held) === Boolean(original.held));
}

/**
 * Run one command: `refresh`, `insert` (a citation at the selection, in a new
 * footnote for a note style), `bibliography` (at the selection) or `edit`
 * (`values.field`'s citation). `values` holds `style`, `key`, `page` and `field`,
 * or `references` for a citation of several.
 */
/**
 * What a finished write left for the person to settle, in the order both panes
 * say it. Each entry names something else, so a pane says all of them, never
 * only the first. `say` holds a pane's own sentence for each.
 */
export function leftToSettle({ warning, kept = [], stale, listKept, outdated, unresolved }, say) {
  const held = kept.filter(({ reason }) => reason === "held").length;
  const edited = kept.length - held - Number(Boolean(listKept));
  return [
    warning,
    edited > 0 && say.edited(edited),
    stale,
    held && say.held(held),
    listKept && say.list(),
    outdated && say.library(),
    unresolved,
  ].filter(Boolean);
}

export async function run(command, values, doc, ibis, beginWrite = () => {}) {
  const app = doc.app ?? "word";
  const inserting = command === "insert" || command === "bibliography";
  const target = inserting ? await doc.captureInsertion?.(command === "bibliography") : undefined;
  let snapshot = await doc.read();
  let set = {};
  // The field whose content the person decides here, unlike what follows from it.
  let own;
  const style = values.style ? { style: values.style, ...(values.defaultStyle ? { default_style: true } : {}) } : {};
  if (values.original && (values.field !== values.original.id || !matchesCitation(snapshot.fields, values.original))) {
    throw new WordActionError("actionCitationChanged");
  }
  if (inserting) {
    // Ask for nothing Ibis would refuse before touching the document.
    const citation = command === "bibliography" ? "bibliography" : values.resolvedReferences
      ? { "resolved-citation": values.resolvedReferences } : { citation: cite(values) };
    const first = await ask(ibis, request(app, snapshot, style)).catch((error) => {
      if (command !== "insert" || error.values?.reason !== "unreadable-field") throw error;
      // Ask the engine whether this insert depends on the unreadable citation.
      const pending = { id: "pending", code: "", text: "", note: 0 };
      return ask(ibis, request(app, { ...snapshot, fields: [...snapshot.fields, pending] }, style, { pending: citation }));
    });
    const notes = command === "insert" && Boolean(first.notes);
    // Word can prepare a field at the caret in memory, so
    // Word sees just one change including the result and any renumbering.
    if (command === "insert" && doc.insertCitation) {
      let answer;
      const result = await doc.insertCitation(target, snapshot, notes, async (ordered, id) => {
        answer = await ask(ibis, request(app, ordered, style, { [id]: citation }));
        return answer;
      }, beginWrite);
      reportChanges(result, snapshot, answer);
      // Word numbers fields by position. An insertion can move an edited
      // field, so offer the action only for a unique, unchanged match.
      const actions = result.kept?.filter(({ original }) => original);
      if (actions?.length) {
        const current = await doc.read();
        for (const kept of actions) {
          const { code, text } = kept.original;
          const matches = current.fields.filter(field => field.code === code && field.text === text);
          if (matches.length === 1) kept.id = kept.original.id = matches[0].id;
          else delete kept.original;
        }
      }
      return result;
    }
    // A new bibliography goes under a heading of its own, as the style names its list.
    const insert = command === "insert"
      ? { kind: "citation", code: PLACEHOLDER, footnote: notes, raised: Boolean(first.raised) }
      : { kind: "bibliography", code: BIBLIOGRAPHY, heading: first.bibliography_heading };
    const { code } = insert;
    const id = await doc.placeholder(insert, target, snapshot, beginWrite);
    try {
      const next = await doc.read();
      const existing = next.fields.filter((field) => field.id !== id);
      // Inserting a field can renumber fields and notes. Removing the new
      // field from the snapshot must leave the previous contents in order.
      if ((target && !next.fields.some((field) => field.id === id && field.code === code && !field.text))
          || next.prefs !== snapshot.prefs || existing.length !== snapshot.fields.length
          || next.fields.length !== existing.length + 1
          || existing.some((field, index) => field.code !== snapshot.fields[index].code
            || field.text !== snapshot.fields[index].text)) {
        throw new WordActionError("actionPlaceholderChanged");
      }
      snapshot = next;
      set = { [id]: citation };
      return await store(doc, snapshot, await ask(ibis, request(app, snapshot, style, set)), beginWrite);
    } catch (failure) {
      // Live clients remove their own empty placeholder; file clients discard
      // their unsaved edits when they close the document.
      try {
        await doc.remove?.(id);
      } catch {
        throw new WordActionError("emptyLeft", { message: failure?.message ?? String(failure) }, { cause: failure });
      }
      throw failure;
    }
  }
  if (command === "review-bibliography") {
    const field = snapshot.fields.find(isBibliography);
    if (!field) throw new WordActionError("actionNeedField");
    const answer = await ask(ibis, request(app, snapshot, style, { [field.id]: { "edit-bibliography": {} } }));
    return { snapshot, field: field.id, entries: answer.entries ?? [], listKept: listKept(snapshot, answer) };
  }
  if (command === "edit") {
    if (!snapshot.fields.some(({ id, code }) => id === values.field && code.includes("ZOTERO_ITEM CSL_CITATION "))) {
      throw new WordActionError("actionNeedField");
    }
    set = { [values.field]: { citation: cite(values) } };
    own = values.field;
  } else if (command === "revise") {
    const { damaged, unsorted } = values.original;
    // Nothing of a damaged citation is left to keep, so its references are all new.
    set = { [values.field]: damaged ? { citation: values.references.map((reference) => reference.cite) }
      : { correct: { cites: values.references, unsorted } } };
    own = values.field;
  } else if (command === "keep" || command === "restore") {
    set = { [values.field]: command };
    if (command === "restore") own = values.field;
  } else if (command === "edit-bibliography") {
    checkUnchanged(snapshot, values.snapshot);
    set = { [values.field]: { "edit-bibliography": { [values.uri]: values.text } } };
    own = values.field;
  } else if (command === "language") {
    return store(doc, snapshot, await ask(ibis, request(app, snapshot, { ...style, locale: values.locale ?? "" })));
  } else if (command === "document-options") {
    const prefs = snapshot.prefs ?? (await ask(ibis, request(app, snapshot, style))).prefs;
    const answer = await ask(ibis, request(app, { ...snapshot, prefs: withDocumentOptions(prefs, values) }));
    return store(doc, snapshot, answer);
  } else if (command !== "refresh") {
    throw new WordActionError("actionUnknownCommand", { command });
  }
  const update = (document, more = {}) => ask(ibis, {
    ...request(app, document, style, set),
    ...more,
    ...(values.currentLibrary ? { current_library: true } : {}),
  });
  let answer;
  try {
    answer = await update(snapshot);
  } catch (error) {
    if (command !== "refresh" || error.values?.reason !== "zotero-confirmation"
        || !await values.confirmZotero?.()) throw error;
    // Only the request refused before a write can be resubmitted. store
    // checks that the person is still looking at the same fields.
    const adopted = await ask(ibis, { ...request(app, snapshot, style), adopt_zotero: true });
    return store(doc, snapshot, adopted);
  }
  if (command !== "refresh" || !answer.move_fields?.length) return store(doc, snapshot, { ...answer, own });
  // A restyle between note and in-text styles moves the citations, as Zotero
  // does. The second answer is whole: the moves, and every field as they leave
  // the document. Nothing is left to ask once the document starts to change.
  if (!doc.convert) throw new WordActionError("actionStylePlacement");
  const kept = new Set(answer.kept?.map(({ id }) => id));
  const places = await doc.places(answer.notes, answer.move_fields, snapshot, kept);
  // A place Word cannot safely move is fixed for this plan only. The engine
  // still formats it, and numbers the other notes around it.
  const fixed = new Set(answer.move_fields);
  for (const place of places) for (const id of place.ids) fixed.delete(id);
  const fields = snapshot.fields.map((field) => fixed.has(field.id) ? { ...field, fixed: true } : field);
  answer = await update({ ...snapshot, fields }, { places });
  if (!answer.steps?.length) return store(doc, snapshot, answer);
  await whole(doc, snapshot, () => doc.convert(answer.steps, snapshot));
  return whole(doc, snapshot, async () => {
    if (doc.applyMoved) {
      const { result, moved, followed } = await doc.applyMoved((now) => follow(answer, snapshot, now, places));
      return reportChanges(result, moved, followed);
    }
    const moved = await doc.read();
    return store(doc, moved, follow(answer, snapshot, moved));
  }, true);
}

/** Turn every citation and bibliography into plain text; returns how many. */
export async function unlink(doc) {
  return doc.unlink(await doc.read());
}

/** A document's citation language, or null for the style's own. */
export function documentLanguage({ prefs }) {
  return prefs?.match(/<style\b[^>]*\slocale="([^"]*)"/)?.[1] || null;
}

const DOCUMENT_OPTIONS = {
  includeUrl: "includeURL",
  journalAbbreviations: "automaticJournalAbbreviations",
  delayUpdates: "delayCitationUpdates",
};
const PREFS_ELEMENT = /(<prefs(?=[\s/>])[^>]*?)(?:\/>|>([\s\S]*?)<\/prefs\s*>)/;
const PREF_ELEMENTS = /<!--[\s\S]*?-->|<pref(?=\s)[^>]*>(?:\s*<\/pref\s*>)?/g;

function prefAttribute(element, name) {
  if (element.startsWith("<!--")) return undefined;
  return element.match(new RegExp(`\\s${name}\\s*=\\s*(["'])(.*?)\\1`))?.[2];
}

/** A document's rendering options. Absent preferences are off. */
export function documentOptions({ prefs }) {
  // A new document abbreviates journals where its style does, as in Zotero.
  if (!prefs) return { includeUrl: false, journalAbbreviations: true, delayUpdates: false };
  const body = prefs.match(PREFS_ELEMENT)?.[2] ?? "";
  const values = new Map([...body.matchAll(PREF_ELEMENTS)].map(([element]) => [
    prefAttribute(element, "name"), prefAttribute(element, "value"),
  ]));
  return Object.fromEntries(Object.entries(DOCUMENT_OPTIONS).map(([option, name]) => [
    option, ["true", "1"].includes(values.get(name)),
  ]));
}

function withDocumentOptions(prefs, values) {
  const updates = Object.entries(DOCUMENT_OPTIONS).filter(([option]) => typeof values[option] === "boolean");
  if (!updates.length) return prefs;
  if (!PREFS_ELEMENT.test(prefs)) prefs = prefs.replace(/<\/data\s*>\s*$/, "<prefs/></data>");
  return prefs.replace(PREFS_ELEMENT, (_, start, body = "") => {
    for (const [option, name] of updates) {
      const element = `<pref name="${name}" value="${values[option]}"/>`;
      body = body.replace(PREF_ELEMENTS, (pref) => prefAttribute(pref, "name") === name ? "" : pref);
      body += element;
    }
    return `${start}>${body}</prefs>`;
  });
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

/** The document is no longer the one `scan` read, so its places may be others. */
export const scanStale = ({ citations }) => new WordActionError(citations ? "actionTypedChanged" : "actionCluesChanged");

/** Format every selected clue before queuing any edits in Word. */
export const citeClues = (doc, scan, selected, ibis, newStyle) =>
  formatClues(doc, scan, selected, ibis, newStyle, (notes, format) => doc.replaceClues(scan, selected, notes, format));

// Without the previous text's digest the engine cannot detect a hand-edited list.
function hasBibliographyDigest(code) {
  try {
    const data = JSON.parse(code.slice(code.indexOf("{"), code.lastIndexOf("}") + 1));
    return typeof data.ibisText === "string" && data.ibisText.length > 0;
  } catch {
    return false;
  }
}

async function formatClues(doc, scan, selected, ibis, newStyle, use) {
  const app = doc.app ?? "word";
  const snapshot = await doc.read();
  const style = newStyle ? { style: newStyle, default_style: true } : {};
  const { notes } = await ask(ibis, request(app, snapshot, style));
  if (notes && scan.citations) throw new WordActionError("actionTypedNotes");
  return use(notes, (ordered) => {
    if (!unchanged(snapshot, { prefs: ordered.prefs, fields: ordered.original })) throw scanStale(scan);
    const params = request(app, ordered, style, Object.fromEntries(
      selected.map(({ index, references }) => [`clue-${index}`, { citation: references }]),
    ));
    if (scan.citations) {
      for (const field of params.fields) {
        if (isBibliography(field) && !hasBibliographyDigest(field.code)) field.held = true;
      }
    }
    return ask(ibis, params);
  });
}

/**
 * The citations a document has only as text. A `sure` one is settled by the
 * document's own list, and the style writes exactly its words again; `says` has
 * the other words where only those are in the way.
 */
export async function findTyped(doc, lookup, ibis, newStyle) {
  // Keep yearless list entries and quotation boundaries across paragraphs.
  const scan = await doc.typed(async (paragraphs, prefs) => (await lookup({ paragraphs, prefs, style: newStyle })).citations);
  const typed = scan.citations.map((citation, index) => ({
    ...citation, index, place: scan.places[index] === "italic" ? "text" : scan.places[index],
    sure: ["text", "italic"].includes(scan.places[index]) && citation.references.every(({ doubt }) => !doubt),
  })).filter(({ place }) => place !== "live");
  // One that stays text can change what the others say, as `2020a` without its `2020b`.
  let count = 0;
  for (;;) {
    const sure = typed.filter((citation) => citation.sure);
    if (!sure.length) break;
    const { words: says, count: changed, formatted } = await typedWords(doc, scan, sure.map((citation) => chosen(citation)), ibis, newStyle);
    const other = sure.filter(({ index, cite }) => formatted.has(index) || !sameWords(says.get(index), cite));
    for (const row of other) if (formatted.has(row.index)) row.place = "formatted";
    for (const citation of other) Object.assign(citation, { sure: false, says: says.get(citation.index) });
    if (!other.length) {
      count = changed;
      break;
    }
  }
  return { scan, typed, count };
}

// Only the engine chooses default works. A null suggestion must stay open.
export function typedReview({ references, distinct }) {
  const doubts = [...new Set(references.map(({ doubt }) => doubt).filter(Boolean))];
  const picks = references.map((_, i) => distinct ? distinct[i] ?? -1 : 0);
  return { picks, doubts: doubts.includes("several") ? doubts.filter((reason) => reason !== "no-list") : doubts };
}

/** A typed citation with the work picked for each reference, as `citeClues` takes it. */
export const chosen = ({ index, references, distinct }, picks = typedReview({ references, distinct }).picks) => ({
  index,
  records: references.map(({ candidates }, at) => candidates[picks[at] ?? 0].record),
  references: references.map(({ candidates, locator, prefix, suppress_author }, at) => ({
    item: { by: "id", value: candidates[picks[at] ?? 0].item },
    locator: locator ?? null,
    ...(prefix ? { prefix } : {}),
    ...(suppress_author ? { suppress_author } : {}),
  })),
});

/** What the style writes for each of `selected` when these are live, by index. Writes nothing. */
export async function typedWords(doc, scan, selected, ibis, newStyle) {
  const answer = await formatClues(doc, scan, selected, ibis, newStyle,
    (notes, format) => doc.tryClues(scan, selected, notes, format));
  return typedEdits(selected, answer, scan);
}

export function typedEdits(selected, answer, scan) {
  const formatted = new Set();
  const edits = new Map(answer.edits.map((edit) => [edit.id, edit]));
  if (edits.size !== answer.edits.length) throw new WordActionError("actionCluesNotFormatted");
  const words = new Map();
  for (const { index, records } of selected) {
    const edit = edits.get(`clue-${index}`);
    if (!edit || edit.code_only || !editText(edit).trim()) throw new WordActionError("actionCluesNotFormatted");
    const items = citationData(edit)?.citationItems;
    if (!Array.isArray(items) || items.length !== records.length || items.some(({ itemData }, at) =>
      !records[at] || JSON.stringify(itemData) !== JSON.stringify(records[at]))) {
      throw new WordActionError("actionTypedWorkChanged", { index });
    }
    if (scan.places[index] === "italic") {
      const { cite } = scan.citations[index];
      const runs = edit.paragraphs.flat();
      const mask = runs.map(({ text, italic }) => (italic ? "i" : ".").repeat(text.length)).join("");
      const length = records[0].title.length;
      if (!sameWords(editText(edit), cite) || mask !== "." + "i".repeat(length) + ".".repeat(cite.length - length - 1)) {
        formatted.add(index);
      }
    }
    words.set(index, editText(edit));
  }
  return { words, formatted, count: answer.edits.length - selected.length };
}

export function changedWords(selected, { words, formatted, count }, expected) {
  if (formatted?.size) throw new WordActionError("actionTypedChanged");
  const other = new Map(selected.filter(({ index, says }) => !sameWords(words.get(index), says))
    .map(({ index }) => [index, words.get(index)]));
  if (count !== expected) return { other, count };
  if (other.size) return { other };
}

/**
 * Make `selected` live, each only with the words its `says` has shown the
 * person. Where the style would write others, nothing is written and those
 * come back instead.
 */
export async function repairTyped(doc, scan, selected, ibis, newStyle, count = 0) {
  const left = [];
  while (selected.length) {
    let result;
    try {
      const preview = await typedWords(doc, scan, selected, ibis, newStyle);
      result = changedWords(selected, preview, count) ?? await citeClues(doc, { ...scan, count }, selected, ibis, newStyle);
    } catch (error) {
      if (error.word !== "actionTypedWorkChanged" || !selected.some(({ index }) => index === error.values.index)) throw error;
      result = { skipped: [error.values.index], changed: true };
    }
    if (result.partial) return result;
    if (!result.skipped) {
      const outcome = result.other ? result : { repaired: selected.length };
      return left.length ? { ...outcome, left } : outcome;
    }
    // Removing a citation can change year letters, other fields and the list.
    // Format the smaller selection again before allowing a single write.
    for (const index of result.skipped) left.push({ index, changed: Boolean(result.changed) });
    selected = selected.filter(({ index }) => !result.skipped.includes(index));
  }
  return { repaired: 0, left };
}

/** The same words to a reader: a space or dash of another kind is no other word. */
export function sameWords(one, other) {
  const [here, there] = [one, other].map((text) => text.replace(/[\u00a0\u2009\u202f]/g, " ").replace(/[\u2010-\u2013]/g, "-").replaceAll("’", "'"));
  return here === there;
}

/** One entry at a time, using the engine's style order and the exact document
 * revision that supplied the list. The host owns the write and Undo. */
export function bibliographyEditor(container, review, words, save) {
  const doc = container.ownerDocument;
  const select = doc.createElement("select");
  select.setAttribute("aria-label", words.editBibliography);
  const input = doc.createElement("textarea");
  input.setAttribute("aria-label", words.entryText);
  input.rows = 4;
  for (const [uri, original] of review.entries) {
    const option = doc.createElement("option");
    option.value = uri;
    option.textContent = original;
    select.append(option);
  }
  function button(label, action) {
    const button = doc.createElement("button");
    button.type = "button";
    button.textContent = label;
    button.onclick = action;
    return button;
  }
  const write = text => save({ snapshot: review.snapshot, field: review.field, uri: select.value, text });
  const restore = button(words.restoreEntry, () => write(null));
  const omit = button(words.omitEntry, () => write(""));
  const apply = button(words.save, () => write(input.value));
  const cancel = button(words.cancel, () => container.replaceChildren());
  input.oninput = () => { apply.disabled = !input.value.trim() || /[\r\n]/.test(input.value); };
  select.onchange = () => {
    const [, original, custom] = review.entries[select.selectedIndex];
    input.value = custom ?? original;
    restore.disabled = custom == null;
    omit.disabled = custom === "" || review.entries.filter(([, , value]) => value !== "").length < 2;
    input.oninput();
  };
  select.onchange();
  container.replaceChildren(select, input, apply, omit, restore, cancel);
  select.focus();
}
