// SPDX-License-Identifier: MIT
// Ibis for Obsidian: one command searches your references with the `ibis`
// command and inserts the citation where you are writing, in the format Ibis
// uses for Obsidian (Pandoc unless you chose another). Plain JavaScript that
// Obsidian loads as it is, with no build step and no dependencies.
"use strict";

const { ItemView, MarkdownView, Notice, Plugin, PluginSettingTab, Setting, SuggestModal, TFile, normalizePath } = require("obsidian");
const { execFile, spawn } = require("child_process");
const { homedir } = require("os");
const { join } = require("path");

// Obsidian started from the Dock or Start menu may not see the PATH a terminal
// has, so the places Ibis and Homebrew install the command are tried too.
const COMMANDS = [
  "ibis",
  join(homedir(), ".local", "bin", "ibis"),
  "/opt/homebrew/bin/ibis",
  "/usr/local/bin/ibis",
];
// Obsidian's identity in Ibis's app list, where a per-app format is kept.
const APP_ID = process.platform === "win32" ? "obsidian.exe" : "md.obsidian";
const DEFAULTS = { command: "", file: "", zotero: false, notes: "References", template: "" };
// A reference note when no template is chosen. In the front matter Ibis quotes
// each value, so a title with a colon stays one value.
const TEMPLATE = `---
citekey: {{citekey}}
title: {{title}}
authors: {{authors}}
year: {{year}}
doi: {{doi}}
---

# {{title}}

{{byline}}{{container}}

{{abstract}}

## Notes

`;
const NO_MATCHES = "No matching references";
// The most note text the panel sends to `ibis verify`, and what it says beyond that.
const VERIFY_BYTES = 64 * 1024;
const TOO_LONG = "This note is longer than the panel reads at once (64 KB), so its citations are not listed.";
// The references panel's view type.
const VIEW = "ibis-references";
// How long typing pauses before a search is sent.
const PAUSE_MS = 80;
const NOT_INSTALLED =
  "Ibis: the ibis command was not found. Install it in Ibis › Settings › AI Apps › Command line, or set its path in this plugin's settings.";

/** Runs `ibis ARGS`; exit 1 means findings and still carries the answer. */
function run(plugin, args, input) {
  const candidates = plugin.settings.command ? [plugin.settings.command] : plugin.found ? [plugin.found] : COMMANDS;
  return new Promise((resolve, reject) => {
    const attempt = (index) => {
      const child = execFile(candidates[index], args, { timeout: 15_000, maxBuffer: 16 * 1024 * 1024, windowsHide: true }, (error, stdout, stderr) => {
        if (error && error.code === "ENOENT") {
          if (index + 1 < candidates.length) return attempt(index + 1);
          return reject(new Error(NOT_INSTALLED));
        }
        if (!plugin.settings.command) plugin.found = candidates[index];
        if (error && error.code !== 1) return reject(new Error(`Ibis: ${firstLine(stderr) || error.message}`));
        resolve({ stdout, stderr });
      });
      // If the command exits before reading stdin, its callback reports why.
      child.stdin.on("error", () => {});
      child.stdin.end(input);
    };
    attempt(0);
  });
}

function firstLine(text) {
  return String(text || "").trim().replace(/^ibis: /, "").split("\n")[0];
}

/** Library options, as `ibis --file` and `--zotero` take them; none means the app's choice. */
function libraries(settings) {
  const args = [];
  for (const file of settings.file.split("\n").map((line) => line.trim()).filter(Boolean)) args.push("--file", file);
  if (settings.zotero) args.push("--zotero");
  return args;
}

/**
 * One `ibis serve --stdio` kept running while the plugin is on, so a search
 * answers as you type instead of starting the command for every key. It
 * speaks JSON-RPC with Content-Length frames. Anything it cannot answer is
 * left to the one-off command, whose message says why in words.
 */
class Engine {
  constructor(plugin) {
    this.plugin = plugin;
    this.child = null;
    this.pending = new Map();
    this.next = 0;
    this.generation = 0;
  }

  /** The running server, started once however many requests ask at the same time. */
  start() {
    if (this.child) return Promise.resolve(this.child);
    if (!this.starting) {
      this.starting = this.spawn().finally(() => {
        this.starting = null;
      });
    }
    return this.starting;
  }

  async spawn() {
    const generation = this.generation;
    if (!this.plugin.settings.command && !this.plugin.found) await run(this.plugin, ["--version"]);
    // Stopped while the command was being found: start nothing.
    if (generation !== this.generation) throw new Error("ibis serve stopped");
    const command = this.plugin.settings.command || this.plugin.found;
    const chosen = libraries(this.plugin.settings);
    const child = spawn(command, ["serve", "--stdio", ...(chosen.length ? chosen : ["--app-libraries"])], { windowsHide: true });
    this.child = child;
    let buffer = Buffer.alloc(0);
    child.stdout.on("data", (data) => {
      buffer = Buffer.concat([buffer, data]);
      for (;;) {
        const head = buffer.indexOf("\r\n\r\n");
        if (head < 0) return;
        const length = Number(/content-length: *(\d+)/i.exec(buffer.subarray(0, head).toString())?.[1]);
        if (!Number.isFinite(length) || buffer.length < head + 4 + length) return;
        const body = buffer.subarray(head + 4, head + 4 + length).toString();
        buffer = buffer.subarray(head + 4 + length);
        let message;
        try {
          message = JSON.parse(body);
        } catch {
          continue;
        }
        const waiting = this.pending.get(message.id);
        if (!waiting) continue;
        this.pending.delete(message.id);
        if (message.error) waiting.reject(Object.assign(new Error(message.error.message), { data: message.error.data }));
        else waiting.resolve(message.result);
      }
    });
    child.stderr.on("data", () => {});
    child.stdin.on("error", () => {});
    const gone = () => {
      if (this.child !== child) return;
      this.child = null;
      for (const waiting of this.pending.values()) waiting.reject(new Error("ibis serve stopped"));
      this.pending.clear();
    };
    child.on("error", gone);
    child.on("exit", gone);
    return child;
  }

  /** Sends one request; `ticket.id` names it so a newer search can cancel it. */
  async call(method, params, ticket = {}) {
    const child = await this.start();
    const id = ++this.next;
    ticket.id = id;
    const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      child.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
      child.stdin.write(body);
    });
  }

  cancel(id) {
    if (!this.child || !this.pending.has(id)) return;
    const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", method: "$/cancelRequest", params: { id } }));
    this.child.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
    this.child.stdin.write(body);
  }

  stop() {
    const child = this.child;
    this.child = null;
    this.starting = null;
    this.generation++;
    for (const waiting of this.pending.values()) waiting.reject(new Error("ibis serve stopped"));
    this.pending.clear();
    if (child) {
      child.stdin.end();
      child.kill();
    }
  }
}

/** Authors and year, as a list row shows them: "Vale and Oro, 2026". */
function byline(csl) {
  const names = (csl.author || csl.editor || []).map((name) => name.family || name.literal).filter(Boolean);
  const year = csl.issued && csl.issued["date-parts"] && csl.issued["date-parts"][0] && csl.issued["date-parts"][0][0];
  return [names.length > 2 ? `${names[0]} et al.` : names.join(" and "), year].filter(Boolean).join(", ");
}

/** One search hit as the modal shows it, with what Ibis read off the query's ends. */
function reference(hit, shorthand) {
  const data = hit.item.object.data;
  const csl = data.csl || {};
  return {
    id: data.id,
    fingerprint: hit.item.fingerprints?.cite,
    key: data.citation_keys && data.citation_keys[0] ? data.citation_keys[0].value : null,
    title: csl.title || "Untitled",
    details: byline(csl),
    locator: shorthand?.locator?.locator || null,
    typed: shorthand?.locator?.typed || "",
    prefix: shorthand?.prefix || "",
  };
}

async function search(plugin, query, ticket) {
  let answer;
  try {
    answer = await plugin.engine.call("search", { query, limit: 20, interpret_locator: true }, ticket);
  } catch (error) {
    if (error.message === NOT_INSTALLED) throw error;
    // A newer search replaced this one.
    if (error.data?.code === "cancelled") return [];
    // The one-off command words the reason, such as a library that moved.
    const { stdout } = await run(plugin, ["search", query, "--json", "--limit", "20", ...libraries(plugin.settings)]);
    const envelope = JSON.parse(stdout);
    if (!envelope.ok) throw new Error(`Ibis: ${envelope.error.code}`);
    return envelope.data.hits.map((hit) => reference(hit));
  }
  return answer.hits.map((hit) => reference(hit, answer.shorthand));
}

/** The citation for the chosen references, in order, in Obsidian's format. */
async function cite(plugin, picks) {
  const items = picks.map((pick) => {
    const item = { item: pick.id, expected_cite: pick.fingerprint };
    if (pick.locator) item.locator = pick.locator;
    if (pick.prefix) item.prefix = [{ text: pick.prefix }];
    return item;
  });
  const { stdout, stderr } = await run(plugin, ["cite", "--request", "--for-app", APP_ID, ...libraries(plugin.settings)], JSON.stringify({ items }));
  const text = stdout.trim();
  if (!text) throw new Error(`Ibis: ${firstLine(stderr) || "no citation for this reference"}`);
  return text;
}

/** How a locator Ibis read reads to a person: `p. 4`, `chapter 2`. */
function typed(locator) {
  if (!locator) return "";
  return locator.term === "page" ? `p. ${locator.value}` : `${locator.term} ${locator.value}`;
}

/** Where a character column (from 1) falls in a line, as the editor counts. */
function unitsBefore(line, column) {
  return [...line].slice(0, column - 1).join("").length;
}

/**
 * The bracketed citation the cursor is in, read by Ibis from the cursor's
 * paragraph, where a Pandoc citation always lies: its range in the editor and
 * each reference with its prefix and page. Null when the cursor is in none.
 */
async function citationAt(plugin, lines, cursor) {
  let first = cursor.line;
  while (first > 0 && lines[first - 1].trim()) first--;
  let last = cursor.line;
  while (last < lines.length - 1 && lines[last + 1].trim()) last++;
  const text = lines.slice(first, last + 1).join("\n");
  if (Buffer.byteLength(text) > VERIFY_BYTES) throw new Error("Ibis: this paragraph is too long to read at once.");
  const answer = await plugin.engine.call("check", { text, kind: "markdown", cited: true });
  if (answer.outcome !== "checked") throw new Error(`Ibis: ${answer.reason || "the citation could not be read"}`);
  const line = lines[cursor.line];
  const column = [...line.slice(0, cursor.ch)].length + 1;
  const found = (answer.cited || []).find(
    (one) =>
      one.end &&
      one.place.line + first - 1 === cursor.line &&
      one.end.line === one.place.line &&
      one.place.column <= column &&
      column <= one.end.column,
  );
  if (!found) return null;
  return {
    from: { line: cursor.line, ch: unitsBefore(line, found.place.column) },
    to: { line: cursor.line, ch: unitsBefore(line, found.end.column) },
    narrative: !!found.narrative,
    cites: found.cites,
  };
}

/** The references of a citation as the picker holds chosen ones. */
async function picksOf(plugin, cites) {
  const picks = [];
  for (const one of cites) {
    const shown = await lookUp(plugin, one.key, true);
    if (!shown) throw new Error(`Ibis: @${one.key} is not in your libraries, so this citation cannot be edited here.`);
    picks.push({ ...reference({ item: shown }), locator: one.locator || null, typed: typed(one.locator), prefix: one.prefix || "" });
  }
  return picks;
}

/** Opens the picker on the citation at the cursor, to change it in place. */
async function editCitation(plugin, editor) {
  try {
    const target = { from: editor.getCursor("from"), to: editor.getCursor("to"), text: editor.getValue() };
    const found = await citationAt(plugin, target.text.split("\n"), target.from);
    if (!found) return new Notice("Ibis: put the cursor in a citation such as [@key, p. 4] to edit it.");
    // The picker writes brackets, prefixes and pages; anything else would be lost.
    if (found.narrative || found.cites.some((one) => one.suffix || one.suppress_author)) {
      return new Notice("Ibis: this citation has parts the picker does not keep, so edit it by hand.");
    }
    const picks = await picksOf(plugin, found.cites);
    if (editor.getValue() !== target.text) return;
    const modal = new CiteModal(plugin, editor);
    modal.target = { from: found.from, to: found.to, text: target.text };
    modal.picks = picks;
    modal.editing = true;
    modal.show();
    modal.open();
  } catch (error) {
    new Notice(error.message);
  }
}

/** How a chosen reference reads in the list of those already chosen. */
function picked(pick) {
  return [pick.prefix, pick.key, pick.typed].filter(Boolean).join(" ");
}

class CiteModal extends SuggestModal {
  constructor(plugin, editor) {
    super(plugin.app);
    this.plugin = plugin;
    this.editor = editor;
    // Where the citation goes: the selection when the command ran, in the note as it was then.
    this.target = { from: editor.getCursor("from"), to: editor.getCursor("to"), text: editor.getValue() };
    this.asked = 0;
    this.newest = { asked: 0, found: [] };
    this.ticket = {};
    this.picks = [];
    this.setPlaceholder("Search by author, title, year or key; add a page such as p 12");
    this.emptyStateText = NO_MATCHES;
    this.setInstructions?.([
      { command: "↵", purpose: "insert" },
      { command: "shift ↵", purpose: "add another" },
      { command: "esc", purpose: "cancel" },
    ]);
    this.chosenEl = this.modalEl?.createDiv?.({ cls: "ibis-chosen" });
    this.inputEl?.parentElement?.before?.(this.chosenEl);
    this.scope?.register?.(["Shift"], "Enter", (event) => {
      event.preventDefault();
      this.add(this.selected());
      return false;
    });
    // Backspace in an empty search takes back the last reference chosen.
    this.scope?.register?.([], "Backspace", () => {
      if (this.inputEl.value || !this.picks.length) return true;
      this.picks.pop();
      this.show();
      this.inputEl.dispatchEvent(new Event("input"));
      return false;
    });
  }

  selected() {
    const chooser = this.chooser;
    return chooser && chooser.values ? chooser.values[chooser.selectedItem] : null;
  }

  /** Keeps a reference to cite with the next ones and clears the search. */
  add(item) {
    if (!this.usable(item)) return;
    this.picks.push(item);
    this.show();
    this.inputEl.value = "";
    this.inputEl.dispatchEvent(new Event("input"));
  }

  show() {
    if (!this.chosenEl) return;
    this.chosenEl.setText(this.picks.length ? `Citing ${this.picks.map(picked).join("; ")}` : "");
  }

  usable(item) {
    if (!item) return false;
    if (!item.key) {
      new Notice("Ibis: this reference has no citation key to cite with.");
      return false;
    }
    if (!item.id || !item.fingerprint) {
      new Notice("Ibis: this result is missing citation details. Search again.");
      return false;
    }
    return true;
  }

  async getSuggestions(query) {
    // Obsidian shows whichever answer arrives last, so each answer shows the
    // current query's results: none while it is still being searched.
    const asked = ++this.asked;
    if (this.ticket.id) this.plugin.engine.cancel(this.ticket.id);
    this.ticket = {};
    if (!query.trim()) {
      // With references chosen, an empty search offers to insert them.
      const found = this.picks.length ? [{ chosen: true }] : [];
      this.newest = { asked, found };
      return found;
    }
    // Typing fast asks once, for the words as they are when the typing pauses.
    await new Promise((resolve) => setTimeout(resolve, PAUSE_MS));
    if (asked !== this.asked) return this.newest.asked === this.asked ? this.newest.found : [];
    let found = [];
    let message = NO_MATCHES;
    try {
      found = await search(this.plugin, query, this.ticket);
    } catch (error) {
      message = error.message;
    }
    if (asked === this.asked) {
      this.newest = { asked, found };
      this.emptyStateText = message;
    }
    return this.newest.asked === this.asked ? this.newest.found : [];
  }

  renderSuggestion(item, el) {
    if (item.chosen) {
      el.createEl("div", { text: `${this.editing ? "Update to" : "Insert"} ${this.picks.map(picked).join("; ")}` });
      return;
    }
    el.createEl("div", { text: item.title });
    const shape = [item.prefix, item.typed].filter(Boolean).join(" … ");
    el.createEl("small", { text: [item.details, item.key || "no citation key", shape].filter(Boolean).join(" · ") });
  }

  async onChooseSuggestion(item) {
    if (item.chosen) return this.insert(this.picks);
    if (!this.usable(item)) return;
    await this.insert([...this.picks, item]);
  }

  async insert(picks) {
    try {
      const text = await cite(this.plugin, picks);
      const { from, to, text: note } = this.target;
      if (this.editor.getValue() !== note) return new Notice("Ibis: the note changed while citing, so nothing was inserted. Try again.");
      this.editor.replaceRange(text, from, to);
    } catch (error) {
      new Notice(error.message);
    }
  }
}

/**
 * The citation key written at character `at` of a line, as Pandoc writes one
 * after `@`, with the trailing punctuation a sentence adds left out. An `@`
 * inside a word, as in an address, starts no key.
 */
function keyAt(line, at) {
  for (const match of line.matchAll(/(^|[^\p{L}\p{N}_@])@([\p{L}\p{N}_][\p{L}\p{N}_:.#$%&\-+?<>~/]*)/gu)) {
    const key = match[2].replace(/[:.#$%&\-+?<>~/]+$/u, "");
    const from = match.index + match[1].length;
    const to = from + 1 + key.length;
    if (at >= from && at <= to) return { key, from, to };
  }
  return null;
}

/** The record a citation key names in the libraries, or null when none does. */
async function lookUp(plugin, key, whole = false) {
  try {
    const shown = await plugin.engine.call("show", { item: { by: "key", value: key } });
    return whole ? shown : shown.object.data;
  } catch (error) {
    if (error.data?.code === "not-found") return null;
    throw error;
  }
}

/** Fills `el` with what a record says, as text: never the library's markup. */
function card(el, key, record) {
  if (!record) {
    el.createEl("div", { text: `@${key}` });
    el.createEl("small", { text: "Not in your libraries." });
    return;
  }
  const csl = record.csl || {};
  el.createEl("div", { cls: "ibis-title", text: csl.title || "Untitled" });
  const where = [csl["container-title"] || csl.publisher, csl.DOI ? `doi:${csl.DOI}` : null].filter(Boolean).join(" · ");
  el.createEl("small", { text: [byline(csl), where].filter(Boolean).join(" · ") });
}

/**
 * What a note cites, from Ibis's own reading of its text: each reference
 * once, in the order first cited, with the lines that cite it.
 */
async function cited(plugin, text) {
  // Ibis reads at most this much pasted text at once.
  if (Buffer.byteLength(text) > VERIFY_BYTES) throw new Error(TOO_LONG);
  const answer = await plugin.engine.call("verify", { text });
  const rows = new Map();
  for (const found of answer.citations) {
    const name = found.key || found.citation;
    const row = rows.get(name) || { key: found.key, citation: found.citation, status: found.status, lines: [], record: null };
    if (!row.lines.includes(found.line)) row.lines.push(found.line);
    rows.set(name, row);
  }
  for (const row of rows.values()) if (row.key) row.record = await lookUp(plugin, row.key);
  return { rows: [...rows.values()], complete: answer.complete };
}

/** A hover card for citation keys, in the editor's own tooltip. */
function hover(plugin) {
  let codemirror;
  try {
    codemirror = require("@codemirror/view");
  } catch {
    return null;
  }
  return codemirror.hoverTooltip(async (view, pos) => {
    const line = view.state.doc.lineAt(pos);
    const found = keyAt(line.text, pos - line.from);
    if (!found) return null;
    let record;
    try {
      record = await lookUp(plugin, found.key);
    } catch {
      return null;
    }
    return {
      pos: line.from + found.from,
      end: line.from + found.to,
      above: true,
      create() {
        const dom = createDiv({ cls: "ibis-hover" });
        card(dom, found.key, record);
        return { dom };
      },
    };
  });
}

/** The side panel listing what the note being written cites. */
class ReferencesView extends ItemView {
  constructor(leaf, plugin) {
    super(leaf);
    this.plugin = plugin;
    this.asked = 0;
  }

  getViewType() {
    return VIEW;
  }

  getDisplayText() {
    return "References";
  }

  getIcon() {
    return "book-open";
  }

  async onOpen() {
    await this.refresh();
  }

  async refresh() {
    const asked = ++this.asked;
    const note = this.plugin.note;
    const el = this.contentEl;
    if (!note || !note.editor) {
      el.empty();
      el.createEl("p", { text: "Open a note to see what it cites." });
      return;
    }
    let answer;
    try {
      answer = await cited(this.plugin, note.editor.getValue());
    } catch (error) {
      if (asked !== this.asked) return;
      el.empty();
      el.createEl("p", { text: [NOT_INSTALLED, TOO_LONG].includes(error.message) ? error.message : `Ibis could not read this note's citations: ${error.message}` });
      return;
    }
    if (asked !== this.asked) return;
    el.empty();
    const missing = answer.rows.filter((row) => row.status === "not-found").length;
    const summary = answer.rows.length ? `${answer.rows.length} cited${missing ? `, ${missing} not in your libraries` : ""}` : "This note cites nothing yet.";
    el.createEl("p", { text: summary });
    for (const row of answer.rows) {
      const item = el.createDiv({ cls: "ibis-reference" });
      if (row.key) card(item, row.key, row.record);
      else {
        item.createEl("div", { text: row.citation });
        item.createEl("small", { text: row.status === "not-found" ? "Not in your libraries." : "Written out in full." });
      }
      if (row.key && row.record) {
        const note = item.createEl("small", { text: " · " });
        const open = note.createEl("a", { text: "note", href: "#" });
        open.addEventListener("click", (event) => {
          event.preventDefault();
          openNote(this.plugin, row.key, row.record.csl || {});
        });
      }
      const lines = item.createEl("small");
      lines.createSpan({ text: " · line " });
      row.lines.forEach((number, index) => {
        if (index) lines.createSpan({ text: ", " });
        const link = lines.createEl("a", { text: String(number), href: "#" });
        link.addEventListener("click", (event) => {
          event.preventDefault();
          const editor = this.plugin.note?.editor;
          if (!editor) return;
          editor.setCursor({ line: number - 1, ch: 0 });
          editor.scrollIntoView({ from: { line: number - 1, ch: 0 }, to: { line: number - 1, ch: 0 } }, true);
          this.app.workspace.setActiveLeaf(this.plugin.note.leaf, { focus: true });
        });
      });
    }
    if (!answer.complete) el.createEl("small", { text: "The note is longer than Ibis reads at once; later citations are not listed." });
  }
}


/** What a template may name, from a record's CSL. */
function fields(key, csl) {
  const people = (csl.author || csl.editor || []).map((name) => name.literal || [name.given, name.family].filter(Boolean).join(" ")).filter(Boolean);
  const year = csl.issued && csl.issued["date-parts"] && csl.issued["date-parts"][0] && csl.issued["date-parts"][0][0];
  return {
    citekey: key,
    title: csl.title || "",
    authors: people,
    year: year ? String(year) : "",
    byline: byline(csl),
    container: csl["container-title"] ? ` · ${csl["container-title"]}` : csl.publisher ? ` · ${csl.publisher}` : "",
    publisher: csl.publisher || "",
    doi: csl.DOI || "",
    url: csl.URL || "",
    abstract: csl.abstract || "",
    type: csl.type || "",
    date: new Date().toISOString().slice(0, 10),
  };
}

/**
 * A template filled in: `{{name}}` becomes the record's value. In the front
 * matter each value is written as a quoted YAML value; in the text, as the
 * library has it. An unknown name is left as it is.
 */
function fill(template, values) {
  const head = /^---\r?\n[\s\S]*?\r?\n---(\r?\n|$)/.exec(template);
  const swap = (text, quoted) => text.replace(/\{\{\s*([a-z]+)\s*\}\}/g, (whole, name) => {
    if (!(name in values)) return whole;
    const value = values[name];
    if (quoted) return JSON.stringify(value);
    return Array.isArray(value) ? value.join(", ") : value;
  });
  if (!head) return swap(template, false);
  return swap(head[0], true) + swap(template.slice(head[0].length), false);
}

/** A file name Obsidian accepts for a citation key. */
function noteName(key) {
  return key.replace(/[*"\\/<>:|?#^[\]]/g, "-");
}

/** Opens the reference's note, making it from the template the first time. */
async function openNote(plugin, key, csl) {
  const { vault, workspace } = plugin.app;
  const folder = normalizePath(plugin.settings.notes.trim() || "/");
  const path = normalizePath(`${folder}/${noteName(key)}.md`);
  let file = vault.getAbstractFileByPath(path);
  if (!file) {
    let template = TEMPLATE;
    if (plugin.settings.template.trim()) {
      const chosen = vault.getAbstractFileByPath(normalizePath(plugin.settings.template.trim()));
      if (!(chosen instanceof TFile)) return new Notice(`Ibis: the template ${plugin.settings.template} was not found.`);
      template = await vault.read(chosen);
    }
    if (folder !== "/" && !vault.getAbstractFileByPath(folder)) await vault.createFolder(folder);
    // A field the record lacks leaves no run of empty lines behind.
    file = await vault.create(path, fill(template, fields(key, csl)).replace(/\n{3,}/g, "\n\n"));
  }
  if (!(file instanceof TFile)) return new Notice(`Ibis: ${path} is a folder, not a note.`);
  await workspace.getLeaf(false).openFile(file);
}

/** Searches, then opens the chosen reference's note. */
class NoteModal extends SuggestModal {
  constructor(plugin) {
    super(plugin.app);
    this.plugin = plugin;
    this.asked = 0;
    this.setPlaceholder("Open the note for a reference: search by author, title, year or key");
    this.emptyStateText = NO_MATCHES;
  }

  async getSuggestions(query) {
    const asked = ++this.asked;
    if (!query.trim()) return [];
    await new Promise((resolve) => setTimeout(resolve, PAUSE_MS));
    if (asked !== this.asked) return [];
    try {
      const answer = await this.plugin.engine.call("search", { query, limit: 20 });
      return asked === this.asked ? answer.hits.map((hit) => ({ ...reference(hit), csl: hit.item.object.data.csl || {} })) : [];
    } catch (error) {
      if (asked === this.asked) this.emptyStateText = error.message === NOT_INSTALLED ? NOT_INSTALLED : `Ibis: ${error.message}`;
      return [];
    }
  }

  renderSuggestion(item, el) {
    el.createEl("div", { text: item.title });
    el.createEl("small", { text: [item.details, item.key || "no citation key"].filter(Boolean).join(" · ") });
  }

  async onChooseSuggestion(item) {
    if (!item.key) return new Notice("Ibis: this reference has no citation key to name its note.");
    await openNote(this.plugin, item.key, item.csl);
  }
}

class IbisSettings extends PluginSettingTab {
  constructor(plugin) {
    super(plugin.app, plugin);
    this.plugin = plugin;
  }

  display() {
    const { containerEl } = this;
    const settings = this.plugin.settings;
    const save = (key) => async (value) => {
      settings[key] = value;
      this.plugin.found = null;
      this.plugin.engine.stop();
      await this.plugin.saveData(settings);
    };
    containerEl.empty();
    new Setting(containerEl)
      .setName("Library files")
      .setDesc("A .bib, CSL-JSON or RIS file to search, one path per line. Leave empty to use the libraries chosen in the Ibis app.")
      .addTextArea((text) => text.setPlaceholder("/path/to/references.bib").setValue(settings.file).onChange(save("file")));
    new Setting(containerEl)
      .setName("Zotero")
      .setDesc("Also search the local Zotero library, open or closed.")
      .addToggle((toggle) => toggle.setValue(settings.zotero).onChange(save("zotero")));
    new Setting(containerEl)
      .setName("Reference notes folder")
      .setDesc("Where Open reference note keeps one note for each reference, named by its citation key.")
      .addText((text) => text.setPlaceholder("References").setValue(settings.notes).onChange(save("notes")));
    new Setting(containerEl)
      .setName("Reference note template")
      .setDesc("A note in this vault to start each reference note from, using {{citekey}}, {{title}}, {{authors}}, {{year}}, {{container}}, {{publisher}}, {{doi}}, {{url}}, {{abstract}}, {{type}} and {{date}}. Leave empty for Ibis's own.")
      .addText((text) => text.setPlaceholder("Templates/Reference.md").setValue(settings.template).onChange(save("template")));
    new Setting(containerEl)
      .setName("ibis command")
      .setDesc("Leave empty to find it on PATH or where Ibis and Homebrew install it.")
      .addText((text) => text.setPlaceholder("ibis").setValue(settings.command).onChange(save("command")));
  }
}

class IbisPlugin extends Plugin {
  async onload() {
    this.settings = Object.assign({}, DEFAULTS, await this.loadData());
    this.found = null;
    this.engine = new Engine(this);
    this.addCommand({
      id: "insert-citation",
      name: "Insert citation",
      editorCallback: (editor) => new CiteModal(this, editor).open(),
    });
    this.addCommand({
      id: "edit-citation",
      name: "Edit citation at cursor",
      editorCallback: (editor) => editCitation(this, editor),
    });
    this.addCommand({
      id: "open-reference-note",
      name: "Open reference note",
      callback: () => new NoteModal(this).open(),
    });
    this.addCommand({
      id: "show-references",
      name: "Show references in this note",
      callback: () => this.reveal(),
    });
    this.addSettingTab(new IbisSettings(this));
    this.registerView(VIEW, (leaf) => new ReferencesView(leaf, this));
    const extension = hover(this);
    if (extension) this.registerEditorExtension(extension);
    // The panel follows the note being written, and its edits once typing pauses.
    this.note = this.app.workspace.getActiveViewOfType(MarkdownView);
    this.registerEvent(this.app.workspace.on("active-leaf-change", (leaf) => {
      if (leaf && leaf.view instanceof MarkdownView && leaf.view !== this.note) {
        this.note = leaf.view;
        this.refresh(0);
      }
    }));
    this.registerEvent(this.app.workspace.on("editor-change", (_editor, info) => {
      if (info === this.note) this.refresh(600);
    }));
  }

  refresh(wait) {
    clearTimeout(this.waiting);
    this.waiting = setTimeout(() => {
      for (const leaf of this.app.workspace.getLeavesOfType(VIEW)) leaf.view.refresh?.();
    }, wait);
  }

  async reveal() {
    let leaf = this.app.workspace.getLeavesOfType(VIEW)[0];
    if (!leaf) {
      leaf = this.app.workspace.getRightLeaf(false);
      await leaf.setViewState({ type: VIEW, active: true });
    }
    this.app.workspace.revealLeaf(leaf);
  }

  onunload() {
    clearTimeout(this.waiting);
    this.engine.stop();
  }
}

module.exports = IbisPlugin;
module.exports.keyAt = keyAt;
module.exports.cited = cited;
module.exports.fill = fill;
module.exports.fields = fields;
module.exports.noteName = noteName;
module.exports.citationAt = citationAt;
