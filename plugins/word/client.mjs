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
    : ["edit", "field-review", "disconnect"].includes(method) ? "fields" : method;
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

/** The engine's side of `run` for a program outside the pane: one process for each document. */
export async function stepping(command, options) {
  const { spawn } = await import("node:child_process");
  const { createInterface } = await import("node:readline");
  const child = spawn(command, ["word", "steps", ...options], { stdio: ["pipe", "pipe", "inherit"], windowsHide: true });
  const closed = new Promise((resolve) => {
    child.on("error", resolve);
    child.on("close", resolve);
  });
  child.stdin.on("error", () => {}); // Report an exited process through its missing answer.
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  return {
    async engine(message) {
      child.stdin.write(`${JSON.stringify(message)}\n`);
      const { value, done } = await lines.next();
      if (done) throw new WordActionError("actionEngineUnavailable");
      return JSON.parse(value);
    },
    close() {
      child.stdin.end();
      return closed;
    },
  };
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
        if (adapter.apply) return adapter.apply(snapshot, answer);
        const prefs = answer.prefs === snapshot.prefs ? null : prefPieces(answer.prefs);
        const texts = new Map(snapshot.fields.map(({ id, text }) => [id, text]));
        const edits = answer.edits.map((edit) => desktopEdit(edit, texts.get(edit.id) ?? ""));
        const changed = prefs || edits.length ? adapter.write(name, prefs, edits) : [];
        if (changed.length) throw new WordActionError("actionDocumentChanged");
      },
    };
    const call = params => fields(ibis, options, params);
    if (command === "return-docs") {
      const { readFileSync } = await import("node:fs");
      let data;
      try { data = JSON.parse(readFileSync(0, "utf8")); }
      catch { throw new WordActionError("actionEngineInvalidReply"); }
      console.log(JSON.stringify(await returnToWord(doc, data, call)));
      return;
    }
    const { engine, close } = await stepping(ibis, options);
    try {
      console.log(JSON.stringify(await run(command, values, doc, engine)));
    } finally {
      await close();
    }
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
  checkUnchanged(await doc.read(), original);
  return doc.apply(original, answer);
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

// What the command is to do and how the document is to look, as the engine takes it.
function asked(command, values, original) {
  const look = {
    ...(values.style ? { style: values.style, restyle: !values.defaultStyle } : {}),
  };
  const field = () => {
    if (!original) throw new WordActionError("actionNeedField");
    const { id, code, text, note = 0, held = false } = original;
    return { id, code, text, note, held };
  };
  const revise = (set) => ({ command: { revise: [field(), set] }, look });
  switch (command) {
    case "insert":
      return { command: values.resolvedReferences ? { "insert-resolved": values.resolvedReferences } : { insert: cite(values) }, look };
    case "bibliography":
      return { command: "bibliography", look };
    case "refresh":
      return { command: values.currentLibrary ? "refresh-from-library" : "refresh", look };
    case "language":
      return { command: "refresh", look: { ...look, locale: values.locale ?? "" } };
    case "document-options":
      return { command: "refresh", look: { ...look, options: {
        include_url: values.includeUrl, journal_abbreviations: values.journalAbbreviations, delay_updates: values.delayUpdates,
      } } };
    case "review-bibliography":
      return { look };
    case "edit":
      return revise({ citation: cite(values) });
    case "revise":
      // Nothing of a damaged citation is left to keep, so its references are all new.
      return revise(original.damaged ? { citation: values.references.map((reference) => reference.cite) }
        : { correct: { cites: values.references, unsorted: Boolean(original.unsorted) } });
    case "keep":
    case "restore":
      return revise(command);
    case "edit-bibliography":
      return revise({ "edit-bibliography": { [values.uri]: values.text } });
    default:
      throw new WordActionError("actionUnknownCommand", { command });
  }
}

function outcome({ written, left = [], style_back, stale, warning, unresolved, list_kept, outdated, unprinted, damaged, tracked }) {
  const kept = left.map(({ original, ...field }) => original
    ? { ...field, original: { ...original, unsorted: field.correction.correct.unsorted } } : field);
  const said = { styleBack: style_back, stale, warning, unresolved, listKept: list_kept, outdated, unprinted, damaged, tracked };
  return { written, kept, ...Object.fromEntries(Object.entries(said).filter(([, value]) => value)) };
}

// What a failed step means for the rest of the change.
function howItFailed(error) {
  if (error?.word === "actionTracking") return "tracking-off";
  if (error?.unconfirmed) return "unconfirmed";
  return ["actionDocumentChanged", "actionPlaceholderChanged"].includes(error?.word) ? "changed" : "failed";
}

// Why the engine stopped. A failure of the document's own app keeps its words.
function stopped({ why, because, reason, style, field, citation, message }, failures, doc, changed) {
  const last = failures.at(-1);
  switch (why) {
    case "changed":
      return last ?? new WordActionError(changed);
    case "halfway":
      return failures.find(({ word }) => ["actionTracking", "actionCopiesLeft"].includes(word))
        ?? (!doc.halfway && last || new WordActionError(doc.halfway ?? "actionHalfway", {}, { cause: failures[0] }));
    case "tracking-off":
      return last ?? new WordActionError("actionTracking");
    case "empty-left": {
      const cause = stopped(because, failures.slice(0, -1), doc, changed);
      return new WordActionError("emptyLeft", { message: cause.message }, { cause });
    }
    case "refused":
      return message ? new Error(message)
        : new WordActionError("actionFieldsRefused", { reason, ...(style ? { style } : {}), ...(field ? { field, citation } : {}) });
    default:
      return last ?? new WordActionError("actionEngineUnavailable");
  }
}

/**
 * Run one command: `refresh`, `insert` (a citation at the selection, in a new
 * footnote for a note style), `bibliography` (at the selection) or one that
 * changes `values.original`, a field as the document showed it. The engine says
 * which step comes next; `doc` carries it out and nothing more. `engine` sends
 * a message and gives the answer. `beginWrite` runs just before the first write.
 */
export async function run(command, values, doc, engine, beginWrite = () => {}) {
  const inserting = command === "insert" || command === "bibliography";
  // The place is where the cursor is now, not after the document is read.
  if (inserting) await doc.capture?.(command === "bibliography");
  let original = values.original;
  if (command === "edit" && !original) original = (await doc.read()).fields.find(({ id }) => id === values.field);
  const start = { app: doc.app ?? "word", ...asked(command, values, original) };
  let last, placed, moved = false, wrote;
  const carryOut = {
    async read() {
      last = await doc.read();
      const { prefs = null, fields, notes = 0, tracked = false } = last;
      return { prefs, notes, tracked, fields: fields.map(({ id, code, text, note, held, fixed }) => ({
        id, code, text, note, ...(held ? { held } : {}), ...(fixed ? { fixed } : {}),
      })) };
    },
    async placeholder({ insert }) {
      return placed = await doc.placeholder(insert, last, beginWrite);
    },
    remove: ({ id }) => doc.remove?.(id),
    // What the person decides here, unlike what follows from it, is theirs.
    async write({ prefs, edits }) {
      await doc.apply(last, { prefs: prefs ?? last.prefs ?? null, edits, own: original?.id }, beginWrite);
      wrote = edits.length;
    },
    places: ({ notes, ids }) => doc.places(notes, ids, last),
    async convert({ steps }) {
      await doc.convert(steps, last);
      moved = true;
    },
    "confirm-zotero": async () => Boolean(await values.confirmZotero?.()),
  };
  const failures = [];
  for (let message = { start }; ;) {
    let answer;
    try {
      answer = await engine(message);
    } catch (error) {
      // Writing is the last step: someone told that it failed would do it again.
      if (wrote !== undefined) return { written: wrote, kept: [] };
      if (moved && doc.halfway) throw new WordActionError(doc.halfway, {}, { cause: error });
      if (placed !== undefined) {
        try {
          await doc.remove?.(placed);
        } catch {
          throw new WordActionError("emptyLeft", { message: error?.message ?? String(error) }, { cause: error });
        }
      }
      throw error;
    }
    const { turn, step, done, entries } = answer;
    if (done) return outcome(done);
    if (entries) return { original: entries.list, entries: entries.entries };
    if (!step) {
      const { reason } = answer.stopped;
      if (command === "review-bibliography" && reason === "kept-edited") return { entries: [], listKept: true };
      if (command === "review-bibliography" && reason === "no-entries") return { entries: [] };
      throw stopped(answer.stopped, failures, doc,
        original && !isBibliography(original) ? "actionCitationChanged" : "actionDocumentChanged");
    }
    let said;
    try {
      const { do: name, ...what } = step;
      said = { did: await carryOut[name](what) ?? null };
    } catch (error) {
      failures.push(error);
      said = { failed: howItFailed(error) };
    }
    message = { said: [turn, said] };
  }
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
  const write = text => save({ original: review.original, uri: select.value, text });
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
