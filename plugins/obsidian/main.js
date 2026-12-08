// SPDX-License-Identifier: MIT
// Ibis for Obsidian: one command searches your references with the `ibis`
// command and inserts the citation where you are writing, in the format Ibis
// uses for Obsidian (Pandoc unless you chose another). Plain JavaScript that
// Obsidian loads as it is, with no build step and no dependencies.
"use strict";

const { EditorSuggest, HoverPopover, ItemView, MarkdownRenderChild, MarkdownView, Notice, Plugin, PluginSettingTab, Setting, SuggestModal, TFile, normalizePath, setIcon } = require("obsidian");
const { execFile, spawn } = require("child_process");
const { homedir } = require("os");
const { join } = require("path");

// Obsidian started from the Dock or Start menu may not see the PATH a terminal
// has, so the places Ibis and Homebrew install the command are tried too.
// The Ibis app's own command comes first, so the plugin and the app always match.
const COMMANDS = [
  ...(process.platform === "darwin" ? ["/Applications/Ibis.app/Contents/MacOS/ibis", join(homedir(), "Applications", "Ibis.app", "Contents", "MacOS", "ibis")] : []),
  "ibis",
  join(homedir(), ".local", "bin", "ibis"),
  "/opt/homebrew/bin/ibis",
  "/usr/local/bin/ibis",
];
// Obsidian's identity in Ibis's app list, where a per-app format is kept.
const APP_ID = process.platform === "win32" ? "obsidian.exe" : "md.obsidian";
// The reference list's style when none is chosen.
const DEFAULT_STYLE = "apa";
const DEFAULTS = { file: "", zotero: false, notes: "References", template: "", suggest: true, trigger: "@", style: DEFAULT_STYLE, render: true };
// What starts @ suggestions: any @, an @ inside square brackets, or @@.
const TRIGGERS = { "@": "@", "[@": "[@ inside brackets", "@@": "@@" };
// Kept on this computer, not in the synced data.json: the ibis command's path
// differs from one computer to the next, and so do the references cited there.
const LOCAL_COMMAND = "ibis-command";
const LOCAL_PICKS = "ibis-picks";
// The code block that shows a note's reference list, kept current.
const BLOCK = "ibis-bibliography";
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
// How many references cited lately an empty search offers.
const RECENT = 12;
// How many cited references this computer remembers.
const PICKS = 200;
const HOUR = 3_600_000;
const MOD = process.platform === "darwin" ? "⌘" : "ctrl";
const UPDATE_IBIS = "Ibis: editing a citation needs a newer ibis command. Update Ibis, then try again.";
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
    container: csl["container-title"] || csl.publisher || "",
    locator: shorthand?.locator?.locator || null,
    typed: shorthand?.locator?.typed || "",
    prefix: shorthand?.prefix || "",
  };
}

async function search(plugin, query, ticket, limit = 20) {
  let answer;
  try {
    answer = await plugin.engine.call("search", { query, limit, interpret_locator: true }, ticket);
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
    if (pick.suffix) item.suffix = [{ text: pick.suffix }];
    if (pick.suppress) item.suppress_author = true;
    if (pick.narrative) item.form = "narrative";
    return item;
  });
  const { stdout, stderr } = await run(plugin, ["cite", "--request", "--for-app", APP_ID, ...libraries(plugin.settings)], JSON.stringify({ items }));
  const text = stdout.trim();
  if (!text) throw new Error(`Ibis: ${firstLine(stderr) || "no citation for this reference"}`);
  return text;
}

// The places a citation can point to, as CSL names them, most used first.
const TERMS = [
  "page", "chapter", "section", "paragraph", "line", "figure", "table", "note", "volume", "book", "part",
  "verse", "column", "folio", "issue", "equation", "appendix", "article-locator", "canon", "elocation",
  "opus", "rule", "scene", "act", "sub-verbo", "supplement", "timestamp", "title-locator", "version",
];
// How a term reads before its value; the others read as their name.
const SHORT = { page: "p.", chapter: "chap.", section: "sec.", paragraph: "para.", line: "l.", figure: "fig.", volume: "vol.", note: "n.", verse: "v." };

/** How a locator reads to a person, as Ibis writes it for Pandoc: `p. 4`, `chap. 2`. */
function typed(locator) {
  if (!locator) return "";
  return `${SHORT[locator.term] || locator.term.replace(/-/g, " ")} ${locator.value}`;
}

/** How a chosen reference reads in the picker, close to how Pandoc writes it. */
function picked(pick) {
  const key = `${pick.suppress ? "-" : ""}@${pick.key}`;
  const after = [typed(pick.locator), pick.suffix].filter(Boolean).join(", ");
  return [pick.prefix, after ? `${key}, ${after}` : key].filter(Boolean).join(" ");
}

/** Where a character column (from 1) falls in a line, as the editor counts. */
function unitsBefore(line, column) {
  return [...line].slice(0, column - 1).join("").length;
}

/**
 * The citation the cursor is in, read by Ibis from the cursor's paragraph,
 * where a Pandoc citation always lies: its range in the editor and each
 * reference with its parts. Null when the cursor is in none.
 */
async function citationAt(plugin, lines, cursor) {
  let first = cursor.line;
  while (first > 0 && lines[first - 1].trim()) first--;
  let last = cursor.line;
  while (last < lines.length - 1 && lines[last + 1].trim()) last++;
  const text = lines.slice(first, last + 1).join("\n");
  if (Buffer.byteLength(text) > VERIFY_BYTES) throw new Error("Ibis: this paragraph is too long to read at once.");
  let answer;
  try {
    answer = await plugin.engine.call("check", { text, kind: "markdown", cited: true });
  } catch (error) {
    if (error.data?.code === "bad-input") throw new Error(UPDATE_IBIS);
    throw error;
  }
  if (answer.outcome !== "checked") throw new Error("Ibis could not read this paragraph's citations.");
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

/** The references of a citation, as the picker holds chosen ones. */
async function picksOf(plugin, found) {
  const picks = [];
  for (const one of found.cites) {
    const shown = await lookUp(plugin, one.key, true);
    if (!shown) throw new Error(`Ibis: @${one.key} is not in your libraries, so this citation cannot be edited here.`);
    picks.push({
      ...reference({ item: shown }),
      locator: one.locator || null,
      prefix: one.prefix || "",
      suffix: one.suffix || "",
      suppress: !!one.suppress_author,
      narrative: found.narrative,
    });
  }
  return picks;
}

/** Opens the picker on the citation at the cursor, to change it in place. */
async function editCitation(plugin, editor) {
  try {
    const text = editor.getValue();
    const cursor = editor.getCursor("from");
    const found = await citationAt(plugin, text.split("\n"), cursor);
    if (!found) return new Notice("Ibis: put the cursor in a citation such as [@key, p. 4] to edit it.");
    const picks = await picksOf(plugin, found);
    if (editor.getValue() !== text) return;
    const modal = new CiteModal(plugin, editor, { from: found.from, to: found.to, text }, picks);
    modal.open();
  } catch (error) {
    new Notice(error.message);
  }
}

/** The reference notes' link for a citation key, as Obsidian resolves it by name. */
function noteLink(key) {
  return `[[${noteName(key)}]]`;
}

/** Counts each reference just cited, and when, for an empty search. */
async function remember(plugin, picks) {
  const now = Date.now();
  const all = { ...plugin.picks };
  for (const { key } of picks) all[key] = { count: (all[key]?.count || 0) + 1, last: now };
  plugin.picks = Object.fromEntries(Object.entries(all).sort((a, b) => b[1].last - a[1].last).slice(0, PICKS));
  plugin.lately = null;
  plugin.app.saveLocalStorage(LOCAL_PICKS, plugin.picks);
}

/**
 * Cited keys, most used lately first: each citation counts eight times within
 * the hour, four times within the day, twice within the week, once within
 * four weeks, and half after that.
 */
function ranked(picks, now = Date.now()) {
  const weight = (last) => {
    const age = now - last;
    return age < HOUR ? 8 : age < 24 * HOUR ? 4 : age < 168 * HOUR ? 2 : age < 672 * HOUR ? 1 : 0.5;
  };
  const score = ([, pick]) => pick.count * weight(pick.last);
  return Object.entries(picks || {})
    .sort((a, b) => score(b) - score(a) || b[1].last - a[1].last)
    .map(([key]) => key);
}

/**
 * The references cited lately that the libraries still hold, looked up one
 * at a time so a long list never fills the server's queue, and kept until
 * the next citation.
 */
function recent(plugin) {
  if (!plugin.lately) {
    plugin.lately = (async () => {
      const found = [];
      for (const key of ranked(plugin.picks)) {
        if (found.length >= RECENT) break;
        const shown = await lookUp(plugin, key, true);
        if (shown) found.push({ ...reference({ item: shown }), recent: true });
      }
      return found;
    })();
    plugin.lately.catch(() => (plugin.lately = null));
  }
  return plugin.lately;
}

/** What an empty search offers: the works this note cites, then those cited most lately. */
async function offered(plugin, text) {
  const here = [];
  for (const key of keysIn(text).slice(0, RECENT)) {
    const shown = await lookUp(plugin, key, true);
    if (shown) here.push({ ...reference({ item: shown }), here: true });
  }
  const lately = (await recent(plugin)).filter((item) => !here.some((one) => one.key === item.key));
  return [...here, ...lately];
}

/**
 * The citation picker. Search by author, title, year or key, with a page and
 * a signal typed after: `see vale lanterns p 12`. Chosen references wait as
 * chips above the search, each opening to change its page, the words around
 * it, or how the author shows; the citation it will write is shown below them.
 */
class CiteModal extends SuggestModal {
  constructor(plugin, editor, target, picks = []) {
    super(plugin.app);
    this.plugin = plugin;
    this.editor = editor;
    // Where the citation goes: the selection when the command ran, in the note as it was then.
    this.target = target || { from: editor.getCursor("from"), to: editor.getCursor("to"), text: editor.getValue() };
    this.editing = !!target;
    this.asked = 0;
    this.newest = { asked: 0, found: [] };
    this.ticket = {};
    this.picks = picks;
    this.openChip = -1;
    this.limit = 30;
    this.setPlaceholder(this.editing ? "Add a reference, or press Enter to update the citation" : "Search by author, title, year or key; add a page such as p 12");
    this.emptyStateText = NO_MATCHES;
    this.setInstructions?.([
      { command: "↵", purpose: this.editing ? "update" : "insert" },
      { command: "shift ↵", purpose: "add another" },
      { command: `${MOD} ↵`, purpose: "author in the sentence" },
      { command: "alt ↵", purpose: "link its note" },
      { command: "esc", purpose: "cancel" },
    ]);
    // The references cited lately, ready before the empty search asks.
    recent(plugin).catch(() => {});
    this.modalEl?.addClass?.("ibis-picker");
    this.headEl = this.modalEl?.createDiv?.({ cls: "ibis-picker-head" });
    this.inputEl?.parentElement?.before?.(this.headEl);
    const key = (modifiers, name, act) =>
      this.scope?.register?.(modifiers, name, (event) => {
        if (!this.typing()) return true;
        event.preventDefault();
        act();
        return false;
      });
    key(["Shift"], "Enter", () => this.add(this.selected()));
    key(["Mod"], "Enter", () => this.choose(this.selected(), { narrative: true }));
    key(["Alt"], "Enter", () => this.link(this.selected()));
    // Backspace in an empty search takes back the last reference chosen.
    this.scope?.register?.([], "Backspace", () => {
      if (!this.typing() || this.inputEl.value || !this.picks.length) return true;
      this.remove(this.picks.length - 1);
      return false;
    });
    this.show();
  }

  /** Keys act on the search only while it has the focus, not a chip's fields. */
  typing() {
    const active = this.inputEl.ownerDocument?.activeElement;
    return !active || active === this.inputEl;
  }

  selected() {
    const chooser = this.chooser;
    return chooser && chooser.values ? chooser.values[chooser.selectedItem] : null;
  }

  /** Keeps a reference to cite with the next ones and clears the search. */
  add(item) {
    if (!item || item.chosen || this.repeats(item)) return;
    if (!this.usable(item)) return;
    this.picks.push({ ...item, recent: false });
    this.changed();
  }

  /** The same reference at the same place is already chosen. */
  repeats(item) {
    const place = (one) => JSON.stringify(one.locator || null);
    return this.picks.some((pick) => pick.key === item.key && place(pick) === place(item));
  }

  remove(index) {
    this.picks.splice(index, 1);
    if (this.openChip >= this.picks.length) this.openChip = -1;
    this.changed();
  }

  /** Redraws the chips and the preview, and asks again with an empty search. */
  changed() {
    this.show();
    this.inputEl.value = "";
    this.inputEl.dispatchEvent(new Event("input"));
    this.inputEl.focus?.();
  }

  show() {
    const head = this.headEl;
    if (!head) return;
    head.empty();
    if (!this.picks.length) {
      head.toggleClass?.("is-empty", true);
      return;
    }
    head.toggleClass?.("is-empty", false);
    const chips = head.createDiv({ cls: "ibis-chips" });
    this.picks.forEach((pick, index) => {
      const chip = chips.createDiv({ cls: `ibis-chip${index === this.openChip ? " is-open" : ""}` });
      chip.setAttr?.("aria-label", `${pick.title}. Click to change its page or wording.`);
      chip.createSpan({ cls: "ibis-chip-text", text: picked(pick) });
      const remove = chip.createEl("button", { cls: "ibis-chip-remove clickable-icon", text: "×" });
      remove.setAttr?.("aria-label", "Remove");
      remove.addEventListener("click", (event) => {
        event.stopPropagation();
        this.remove(index);
      });
      chip.addEventListener("click", () => {
        this.openChip = this.openChip === index ? -1 : index;
        this.show();
      });
    });
    if (this.openChip >= 0) this.details(head.createDiv({ cls: "ibis-chip-details" }), this.picks[this.openChip]);
    this.previewEl = head.createDiv({ cls: "ibis-preview" });
    this.preview();
  }

  /** The fields of one chosen reference: page, words before and after, the author. */
  details(el, pick) {
    el.createDiv({ cls: "ibis-chip-title", text: pick.title });
    const row = el.createDiv({ cls: "ibis-chip-fields" });
    const field = (label) => {
      const box = row.createEl("label", { cls: "ibis-field" });
      box.createSpan({ cls: "ibis-field-label", text: label });
      return box;
    };
    const where = field("Page or place").createDiv({ cls: "ibis-field-pair" });
    const term = where.createEl("select", { cls: "dropdown" });
    for (const name of TERMS) term.createEl("option", { text: name.replace(/-/g, " "), value: name });
    term.value = pick.locator?.term || "page";
    const value = where.createEl("input", { type: "text", placeholder: "12-14", value: pick.locator?.value || "" });
    const before = field("Before").createEl("input", { type: "text", placeholder: "see", value: pick.prefix || "" });
    const after = field("After").createEl("input", { type: "text", placeholder: "emphasis added", value: pick.suffix || "" });
    const update = () => {
      pick.locator = value.value.trim() ? { term: term.value, value: value.value.trim() } : null;
      pick.prefix = before.value.trim();
      pick.suffix = after.value.trim();
      el.parentElement?.querySelectorAll?.(".ibis-chip-text")?.[this.openChip]?.setText?.(picked(pick));
      this.preview();
    };
    for (const input of [term, value, before, after]) input.addEventListener("input", update);
    term.addEventListener("change", update);
    const toggles = el.createDiv({ cls: "ibis-chip-toggles" });
    const toggle = (label, name) => {
      const box = toggles.createEl("label");
      const check = box.createEl("input", { type: "checkbox" });
      check.checked = !!pick[name];
      box.appendText(` ${label}`);
      check.addEventListener("change", () => {
        pick[name] = check.checked;
        update();
      });
    };
    toggle("Author in the sentence", "narrative");
    toggle("Leave out the author", "suppress");
  }

  /** The first row's words with references chosen. */
  label() {
    return `${this.editing ? "Update to" : "Insert"} ${this.picks.map(picked).join("; ")}`;
  }

  /** Shows the citation as it will be written, in the format Ibis uses here. */
  preview() {
    this.insertEl?.setText?.(this.label());
    clearTimeout(this.previewing);
    const el = this.previewEl;
    if (!el) return;
    const picks = this.picks.slice();
    this.previewing = setTimeout(async () => {
      try {
        const text = await cite(this.plugin, picks);
        if (el.isConnected === false) return;
        el.setText(`${this.editing ? "Updates to" : "Inserts"} ${text}`);
        el.removeClass?.("is-error");
      } catch (error) {
        el.setText(error.message);
        el.addClass?.("is-error");
      }
    }, PAUSE_MS);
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
    let found = [];
    let message = NO_MATCHES;
    if (!query.trim()) {
      // An empty search offers the chosen references, those this note cites, then those cited lately.
      try {
        found = await offered(this.plugin, this.target.text);
        if (asked !== this.asked) return [];
      } catch {
        found = [];
      }
      if (this.picks.length) found.unshift({ chosen: true });
      message = "Type to search your references";
    } else {
      // Typing fast asks once, for the words as they are when the typing pauses.
      await new Promise((resolve) => setTimeout(resolve, PAUSE_MS));
      if (asked !== this.asked) return this.newest.asked === this.asked ? this.newest.found : [];
      // A leading `-` leaves out the author: `-vale p 12` writes [-@vale, p. 12].
      const suppress = /^\s*-(?=\S)/.test(query);
      try {
        found = await search(this.plugin, suppress ? query.replace(/^\s*-/, "") : query, this.ticket, this.limit);
        if (suppress) found.forEach((item) => (item.suppress = true));
      } catch (error) {
        message = error.message;
      }
    }
    if (asked === this.asked) {
      this.newest = { asked, found };
      this.emptyStateText = message;
    }
    return this.newest.asked === this.asked ? this.newest.found : [];
  }

  renderSuggestion(item, el) {
    el.addClass?.("ibis-row");
    if (item.chosen) {
      el.addClass?.("ibis-row-insert");
      this.insertEl = el.createDiv({ cls: "ibis-row-title", text: this.label() });
      el.createDiv({ cls: "ibis-row-meta", text: `${this.picks.length} ${this.picks.length === 1 ? "reference" : "references"}` });
      return;
    }
    const main = el.createDiv({ cls: "ibis-row-main" });
    main.createDiv({ cls: "ibis-row-title", text: item.title });
    const meta = main.createDiv({ cls: "ibis-row-meta" });
    if (item.details) meta.createSpan({ text: item.details });
    if (item.container) meta.createSpan({ cls: "ibis-row-container", text: item.container });
    const side = el.createDiv({ cls: "ibis-row-side" });
    side.createSpan({ cls: "ibis-key", text: item.key || "no citation key" });
    const shape = [item.prefix, item.suppress ? "author left out" : "", item.locator ? typed(item.locator) : item.typed].filter(Boolean).join(" · ");
    if (shape) side.createSpan({ cls: "ibis-badge is-accent", text: shape });
    if (this.picks.some((pick) => pick.key && pick.key === item.key)) side.createSpan({ cls: "ibis-badge", text: "chosen" });
    else if (item.here) side.createSpan({ cls: "ibis-badge", text: "in this note" });
    else if (item.recent) side.createSpan({ cls: "ibis-badge", text: "recent" });
    if (!item.key) el.addClass?.("is-disabled");
  }

  onChooseSuggestion(item) {
    return this.choose(item);
  }

  /** Writes the chosen references, with this one last, and closes. */
  async choose(item, how = {}) {
    if (this.choosing) return;
    if (item && !item.chosen && !this.repeats(item) && !this.usable(item)) return;
    const fresh = item && !item.chosen && !this.repeats(item);
    const picks = fresh ? [...this.picks, { ...item, ...how }] : this.picks;
    if (!picks.length) return;
    this.choosing = true;
    this.close?.();
    await this.write(() => cite(this.plugin, picks));
    remember(this.plugin, picks).catch(() => {});
  }

  /** Writes a link to the chosen reference's note instead of a citation. */
  async link(item) {
    if (!item || item.chosen || !this.usable(item)) return;
    this.close?.();
    await this.write(async () => noteLink(item.key));
  }

  async write(make) {
    try {
      const text = await make();
      const { from, to, text: note } = this.target;
      if (this.editor.getValue() !== note) return new Notice("Ibis: the note changed while citing, so nothing was inserted. Try again.");
      this.editor.replaceRange(text, from, to);
      const lines = text.split("\n");
      this.editor.setCursor?.({ line: from.line + lines.length - 1, ch: (lines.length > 1 ? 0 : from.ch) + lines[lines.length - 1].length });
    } catch (error) {
      new Notice(error.message);
    }
  }
}

/**
 * Opens the picker and answers the citation chosen, as text, without writing
 * it anywhere; null when the picker closes with nothing chosen.
 */
function pick(plugin) {
  return new Promise((resolve) => {
    let done = false;
    const finish = (text) => {
      if (done) return;
      done = true;
      resolve(text);
    };
    const editor = { getCursor: () => ({ line: 0, ch: 0 }), getValue: () => "", replaceRange: (text) => finish(text) };
    const modal = new CiteModal(plugin, editor);
    const write = modal.write.bind(modal);
    modal.write = async (make) => {
      modal.writing = true;
      await write(make);
      finish(null);
    };
    // Obsidian closes the picker before it writes, so wait a turn to see whether it will.
    modal.onClose = () => setTimeout(() => modal.choosing || modal.writing || finish(null), 0);
    modal.open();
  });
}

/**
 * What other plugins and scripts can ask of Ibis, as
 * `app.plugins.plugins.ibis.api.v1`. Templater, QuickAdd and Dataview scripts
 * use it to search, cite and list references without their own copy of Ibis.
 */
function api(plugin) {
  const asReference = async (one) => {
    if (typeof one !== "string") return one;
    const shown = await lookUp(plugin, one.replace(/^@/, ""), true);
    if (!shown) throw new Error(`Ibis: @${one.replace(/^@/, "")} is not in your libraries.`);
    return reference({ item: shown });
  };
  return Object.freeze({
    /** References matching words, a key or a DOI, best first. */
    search: (query, options = {}) => search(plugin, String(query), {}, options.limit || 20),
    /** The citation for references from search, or citation keys, as Obsidian writes it. */
    cite: async (references) => cite(plugin, await Promise.all([].concat(references).map(asReference))),
    /** Opens the picker; answers the chosen citation's text, or null. */
    pick: () => pick(plugin),
    /** A text's citations and reference list in the style its note names. */
    written: (text, path) => written(plugin, String(text), path),
    /** A note's reference list in its style, one Markdown entry each. */
    references: async (path) => {
      const file = plugin.app.vault.getAbstractFileByPath(path);
      if (!(file instanceof TFile)) throw new Error(`Ibis: no note at ${path}.`);
      const found = await written(plugin, await plugin.app.vault.cachedRead(file), path);
      return found.entries.map((entry) => markdown(entryRuns(entry)));
    },
  });
}

/**
 * The cursor is in code or front matter, where `@` starts no citation: inline
 * code on its line, a fenced block above it, or the note's opening `---` block.
 */
function inCode(editor, cursor, before) {
  if ((before.match(/`/g) || []).length % 2) return true;
  let fenced = false;
  let front = editor.getLine(0).trim() === "---" && cursor.line > 0;
  for (let line = front ? 1 : 0; line < cursor.line; line++) {
    const text = editor.getLine(line).trim();
    if (front) {
      if (text === "---" || text === "...") front = false;
    } else if (/^(```|~~~)/.test(text)) fenced = !fenced;
  }
  return front || fenced;
}

/**
 * Suggests references while you type `@` in a note, as Zettlr does: after a
 * space, `[`, `;` or `-`, never inside a word such as an email address. An
 * `@` alone offers the references cited lately.
 */
class KeySuggest extends EditorSuggest {
  constructor(plugin) {
    super(plugin.app);
    this.plugin = plugin;
    this.asked = 0;
    this.ticket = {};
    this.limit = 12;
  }

  onTrigger(cursor, editor) {
    if (!this.plugin.settings.suggest) return null;
    const before = editor.getLine(cursor.line).slice(0, cursor.ch);
    const trigger = this.plugin.settings.trigger;
    const match = (trigger === "@@" ? /(^|[\s[;(-])@@([^\s@[\];,]*)$/u : /(^|[\s[;(-])@([^\s@[\];,]*)$/u).exec(before);
    if (!match || inCode(editor, cursor, before)) return null;
    const at = match.index + match[1].length;
    // With [@, only a citation in square brackets starts suggestions.
    if (trigger === "[@" && !/\[[^\]]*$/u.test(before.slice(0, at))) return null;
    return { start: { line: cursor.line, ch: at }, end: cursor, query: match[2] };
  }

  getSuggestions(context) {
    // Obsidian closes the list on any empty answer, even one for words since
    // replaced, so every answer is the newest search's.
    const asked = ++this.asked;
    // A replaced answer waits for its replacement's, which may itself wait for a newer one.
    const answer = this.find(context.query, asked, context.editor).then((found) => (asked === this.asked ? found : this.newest));
    this.newest = answer;
    return answer;
  }

  async find(query, asked, editor) {
    if (this.ticket.id) this.plugin.engine.cancel(this.ticket.id);
    this.ticket = {};
    try {
      if (!query) return (await offered(this.plugin, editor?.getValue?.() || "")).slice(0, this.limit);
      await new Promise((resolve) => setTimeout(resolve, PAUSE_MS));
      if (asked !== this.asked) return [];
      return (await search(this.plugin, query, this.ticket, this.limit)).filter((item) => item.key);
    } catch {
      return [];
    }
  }

  renderSuggestion(item, el) {
    el.addClass?.("ibis-row");
    el.addClass?.("ibis-suggest");
    const main = el.createDiv({ cls: "ibis-row-main" });
    main.createDiv({ cls: "ibis-row-title", text: item.title });
    main.createDiv({ cls: "ibis-row-meta", text: [item.details, item.container].filter(Boolean).join(" · ") });
    el.createDiv({ cls: "ibis-row-side" }).createSpan({ cls: "ibis-key", text: item.key });
  }

  selectSuggestion(item) {
    const context = this.context;
    if (!context || !item.key) return;
    const text = `@${item.key}`;
    context.editor.replaceRange(text, context.start, context.end);
    context.editor.setCursor({ line: context.start.line, ch: context.start.ch + text.length });
    remember(this.plugin, [item]).catch(() => {});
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

/**
 * The cursor at `at` is in a citation: on a key such as `@vale2024`, or in
 * square brackets that hold one, such as `[see @vale2024, p. 4]`.
 */
function onCitation(line, at) {
  if (keyAt(line, at)) return true;
  const open = line.lastIndexOf("[", at - 1);
  if (open < 0 || line.slice(open, at).includes("]")) return false;
  const close = line.indexOf("]", at);
  return close >= 0 && line.slice(open, close).includes("@");
}

/** Opens the reference note of the key under the cursor, or the note picker. */
async function openNoteAtCursor(plugin) {
  const editor = plugin.app.workspace.getActiveViewOfType(MarkdownView)?.editor;
  const cursor = editor?.getCursor("from");
  const found = cursor && keyAt(editor.getLine(cursor.line), cursor.ch);
  if (!found) return new NoteModal(plugin).open();
  try {
    const record = await lookUp(plugin, found.key);
    if (!record) return new Notice(`Ibis: @${found.key} is not in your libraries.`);
    await openNote(plugin, found.key, record.csl);
  } catch (error) {
    new Notice(error.message);
  }
}

/**
 * The note with its properties blanked, line for line: a reference note's
 * `doi:` is a property, not a citation.
 */
function withoutProperties(text) {
  return text.replace(/^---\r?\n[\s\S]*?\r?\n---(?=\r?\n|$)/, (block) => block.replace(/[^\r\n]/g, ""));
}

/** The keys a note cites, in order, once each, as written. */
function keysIn(text) {
  const keys = [];
  for (const line of withoutProperties(text).split("\n")) {
    for (let at = line.indexOf("@"); at >= 0; at = line.indexOf("@", at + 1)) {
      const found = keyAt(line, at);
      if (found && found.from === at && !keys.includes(found.key)) keys.push(found.key);
    }
  }
  return keys;
}

/**
 * The bracketed citation that `at` is in or at either edge of, such as
 * `[see @vale2024, p. 4; @fen2023]`, with its keys.
 */
function citationSpan(line, at) {
  for (const match of line.matchAll(/\[[^[\]]*@[^[\]]*\]/gu)) {
    const from = match.index;
    const to = from + match[0].length;
    if (at < from || at > to) continue;
    const keys = [];
    for (let i = match[0].indexOf("@"); i >= 0; i = match[0].indexOf("@", i + 1)) {
      const found = keyAt(match[0], i);
      if (found && found.from === i && !keys.includes(found.key)) keys.push(found.key);
    }
    if (keys.length) return { from, to, keys };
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
  const answer = await plugin.engine.call("verify", { text: withoutProperties(text) });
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

/**
 * The note's reference list in the chosen CSL style, in the style's order:
 * each entry's runs of text with their italics and bold, and the row it is.
 */
async function bibliography(plugin, rows) {
  const found = rows.filter((row) => row.record && row.record.id);
  if (!found.length) return [];
  const answer = await plugin.engine.call("cite", {
    items: found.map((row) => ({ item: row.record.id })),
    form: "bibliography-only",
    output: { kind: "csl", style: plugin.settings.style || DEFAULT_STYLE },
  });
  return (answer.display?.nodes || [])
    .filter((node) => Number.isInteger(node.item) && found[node.item])
    .map((node) => ({ row: found[node.item], runs: node.content.filter((run) => run.text.trim() || run.text === " ") }));
}

/**
 * The note's reference list, numbered and lettered as its citations are, or,
 * from an ibis that cannot read a note in a style, the list alone.
 */
async function noteEntries(plugin, text, rows, path) {
  let found;
  try {
    found = await written(plugin, text, path);
  } catch {
    return bibliography(plugin, rows);
  }
  const byKey = new Map(rows.filter((row) => row.key && row.record).map((row) => [row.key, row]));
  return found.entries
    .filter((entry) => byKey.has(entry.key))
    .map((entry) => ({ row: byKey.get(entry.key), runs: entryRuns(entry) }));
}

/** A reference list entry's runs: its number or label, then its text. */
function entryRuns(entry) {
  return [...(entry.margin || []), ...(entry.margin?.length ? [{ text: " " }] : []), ...entry.content];
}

/** One entry's runs as Markdown: `*italic*` and `**bold**`, the rest escaped. */
function markdown(runs) {
  return runs
    .map((run) => {
      const text = run.text.replace(/([\\`*_[\]<>#|])/g, "\\$1");
      const mark = (run.bold ? "**" : "") + (run.italic ? "*" : "");
      if (!mark || !text.trim()) return text;
      // Markdown emphasis cannot start or end with a space, so the spaces stay outside.
      const [, lead, middle, trail] = /^(\s*)([\s\S]*?)(\s*)$/.exec(text);
      return `${lead}${mark}${middle}${[...mark].reverse().join("")}${trail}`;
    })
    .join("")
    .trim();
}

/** Writes an entry's runs into `el` as text, never as markup. */
function runsInto(el, runs) {
  for (const run of runs) {
    let target = el;
    if (run.bold) target = target.createEl("strong");
    if (run.italic) target = target.createEl("em");
    if (target === el) el.appendText(run.text);
    else target.setText(run.text);
  }
}

/** The ids of the Zotero libraries Ibis reads, whose references Zotero can open. */
async function zoteroLibraries(plugin) {
  const answer = await plugin.engine.call("libraries", { action: "list" });
  return new Set(answer.libraries.filter((library) => library.kind === "zotero").map((library) => library.id));
}

/** Opens the reference's PDF in Zotero, or selects the reference when it has none. */
async function openInZotero(plugin, key) {
  for (const target of [{ kind: "pdf" }, { kind: "reveal" }]) {
    try {
      const answer = await plugin.engine.call("zotero-link", { item: { by: "key", value: key }, target });
      window.open(answer.uri);
      return;
    } catch {
      // No PDF: show the reference instead.
    }
  }
  new Notice(`Ibis: Zotero could not open @${key}.`);
}

/**
 * The style and language a note asks for in its own properties, as Pandoc
 * reads them (`csl: chicago-author-date.csl`, `lang: en-GB`), or the chosen
 * style. A `csl` path names the style by its file's name.
 */
function noteStyle(plugin, path) {
  const file = path && plugin.app.vault.getAbstractFileByPath(path);
  const front = (file && plugin.app.metadataCache.getFileCache(file)?.frontmatter) || {};
  return { style: styleName(front.csl) || plugin.settings.style || DEFAULT_STYLE, locale: localeName(front.lang) };
}

/** A style as Pandoc's `csl` names it, a name or a path to a .csl file, by its file name. */
function styleName(csl) {
  return typeof csl === "string" ? csl.trim().split(/[\\/]/).pop().replace(/\.csl$/i, "") : "";
}

/** A language tag such as `de-DE`, or null. */
function localeName(lang) {
  return typeof lang === "string" && /^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$/.test(lang.trim()) ? lang.trim() : null;
}

/**
 * The note as the chosen style prints it, read by Ibis in one pass: each
 * citation with where it starts and ends and its text in the style, with the
 * numbers, year letters and notes the whole note gives it, and the
 * reference list. Answers are kept for the last few texts.
 */
function written(plugin, text, path, chosen = false, want = null) {
  const own = noteStyle(plugin, path);
  const asked = { style: want?.style || own.style, locale: want?.locale || own.locale };
  const { style, locale } = chosen ? { style: plugin.settings.style || DEFAULT_STYLE, locale: null } : asked;
  if (path && plugin.styles && !plugin.styles.has(path)) plugin.styles.set(path, `${own.style}\u0000${own.locale || ""}`);
  const cacheKey = `${style}\u0000${locale || ""}\u0000${text}`;
  const kept = plugin.written.get(cacheKey);
  if (kept) return kept;
  const request = { text, kind: "markdown", cited: true, style };
  if (locale) request.output_locale = locale;
  const answer = plugin.engine.call("check", request).then((checked) => {
    if (checked.outcome !== "checked" || !checked.written) throw new Error(UPDATE_IBIS);
    const lines = text.split("\n");
    const notes = !!checked.written.notes;
    let note = 0;
    const citations = (checked.cited || []).map((cited, index) => {
      const runs = checked.written.citations[index] || null;
      const missing = (checked.findings || []).filter((finding) => finding.key && samePlace(finding.place, cited.place) && !["renamed", "quote-without-locator"].includes(finding.problem));
      const one = { cited, runs, note: runs && notes ? ++note : 0, source: null, missing: missing.map((finding) => finding.key) };
      if (cited.end && cited.end.line === cited.place.line) {
        one.source = [...lines[cited.place.line - 1]].slice(cited.place.column - 1, cited.end.column - 1).join("");
      }
      return one;
    });
    return { citations, notes, entries: checked.written.entries || [] };
  });
  // A style or language the note names that Ibis does not have: the chosen style.
  const named = !chosen && (asked.style !== (plugin.settings.style || DEFAULT_STYLE) || asked.locale);
  const result = named ? answer.catch((error) => (error.message === UPDATE_IBIS ? Promise.reject(error) : written(plugin, text, path, true))) : answer;
  plugin.written.set(cacheKey, result);
  result.catch(() => plugin.written.delete(cacheKey));
  // Only the newest few texts are kept: the open notes as they read now.
  while (plugin.written.size > 8) plugin.written.delete(plugin.written.keys().next().value);
  return result;
}

function samePlace(a, b) {
  return !!a && !!b && a.line === b.line && a.column === b.column;
}

/**
 * An `ibis-bibliography` block's options, one per line: `style: ieee` or a
 * .csl path, `lang: de-DE`, and `from: [[Chapter 1]], [[Chapter 2]]` for one
 * list across several notes, in that order.
 */
function blockOptions(source) {
  const options = { style: "", locale: null, from: [] };
  for (const line of source.split("\n")) {
    const match = /^\s*(style|csl|lang|from)\s*:\s*(.*?)\s*$/iu.exec(line);
    if (!match) continue;
    const name = match[1].toLowerCase();
    if (name === "from") options.from.push(...[...match[2].matchAll(/\[\[([^\]|#]+)(?:[#|][^\]]*)?\]\]/gu)].map((link) => link[1].trim()));
    else if (name === "lang") options.locale = localeName(match[2]);
    else options.style = styleName(match[2]);
  }
  return options;
}

/** The notes a block lists, or its own note, and their text joined in order. */
async function blockText(plugin, options, path) {
  const { metadataCache, vault } = plugin.app;
  const files = options.from.length ? options.from.map((link) => metadataCache.getFirstLinkpathDest(link, path || "")) : [vault.getAbstractFileByPath(path)];
  const found = files.filter((file) => file instanceof TFile);
  const texts = await Promise.all(found.map((file) => vault.cachedRead(file)));
  const missing = options.from.filter((link, index) => !(files[index] instanceof TFile));
  return { paths: found.map((file) => file.path), missing, text: texts.join("\n\n") };
}

/** A live reference list in a note, written again when the notes it reads change. */
class Bibliography extends MarkdownRenderChild {
  constructor(plugin, el, source, path) {
    super(el);
    this.plugin = plugin;
    this.options = blockOptions(source);
    this.path = path;
    this.paths = [path];
  }

  onload() {
    this.plugin.blocks.add(this);
    this.registerEvent(
      this.plugin.app.metadataCache.on("changed", (file) => {
        if (!this.paths.includes(file.path)) return;
        clearTimeout(this.waiting);
        this.waiting = setTimeout(() => this.render(), PAUSE_MS * 4);
      }),
    );
    this.render();
  }

  onunload() {
    clearTimeout(this.waiting);
    this.plugin.blocks.delete(this);
  }

  async render() {
    const asked = (this.asked || 0) + 1;
    this.asked = asked;
    const el = this.containerEl;
    let found, read;
    try {
      read = await blockText(this.plugin, this.options, this.path);
      this.paths = read.paths;
      found = read.text.includes("@") ? await written(this.plugin, read.text, this.path, false, this.options) : { entries: [], citations: [] };
    } catch (error) {
      if (asked !== this.asked) return;
      el.empty();
      el.createEl("small", { cls: "ibis-block-note", text: error.message });
      return;
    }
    if (asked !== this.asked) return;
    el.empty();
    el.addClass("ibis-bibliography");
    for (const entry of found.entries) {
      const runs = entryRuns(entry);
      runsInto(el.createDiv({ cls: "ibis-entry-text" }), runs);
    }
    const missing = new Set(found.citations.flatMap((one) => one.missing));
    const notes = [];
    if (!found.entries.length) notes.push(read.paths.length > 1 ? "These notes cite nothing in your libraries yet." : "This note cites nothing in your libraries yet.");
    if (missing.size) notes.push(`Not in your libraries: ${[...missing].map((key) => `@${key}`).join(", ")}.`);
    if (read.missing.length) notes.push(`No note named ${read.missing.map((link) => `[[${link}]]`).join(", ")}.`);
    if (notes.length) el.createEl("small", { cls: "ibis-block-note", text: notes.join(" ") });
  }
}

/** A citation as the style prints it, into `el`: its text, or its note's number. */
function writtenInto(plugin, el, one) {
  el.addClass("ibis-cite");
  if (one.note) {
    el.addClass("is-note");
    el.createEl("sup", { text: String(one.note) });
  } else {
    runsInto(el, one.runs);
  }
  citationHover(plugin, el, one);
}

/**
 * Hovering a citation shown in its style opens Obsidian's own hover card:
 * the note's text for a footnote style, what it was written as, and each
 * reference it names.
 */
function citationHover(plugin, el, one) {
  const keys = keysIn(one.source || "");
  if (!keys.length || !HoverPopover) return;
  const parent = { hoverPopover: null };
  el.addEventListener("mouseover", () => {
    if (parent.hoverPopover) return;
    const popover = new HoverPopover(parent, el, 300);
    const body = popover.hoverEl.createDiv({ cls: "ibis-hover" });
    if (one.note && one.runs) runsInto(body.createDiv({ cls: "ibis-hover-note" }), one.runs);
    body.createEl("code", { cls: "ibis-hover-source", text: one.source });
    Promise.all(keys.map((key) => lookUp(plugin, key)))
      .then((records) => keys.forEach((key, index) => card(body.createDiv({ cls: "ibis-hover-item" }), key, records[index])))
      .catch(() => {});
  });
}

/**
 * In reading view, shows each citation as the chosen style prints it in
 * this note, `(Vale, 2024a, p. 4)` or a note's number, with its source in
 * the tooltip. A citation Ibis cannot write, or split by other markup, is
 * left as written.
 */
async function renderCitations(plugin, el, ctx) {
  if (!plugin.settings.render) return;
  const info = ctx.getSectionInfo?.(el);
  if (!info || !info.text.includes("@")) return;
  let found;
  try {
    found = await written(plugin, info.text, ctx.sourcePath);
  } catch {
    return;
  }
  for (const one of found.citations) {
    const line = one.cited.place.line - 1;
    if (!one.source || line < info.lineStart || line > info.lineEnd) continue;
    if (one.runs) replaceText(el, one.source, (span) => writtenInto(plugin, span, one));
    else if (one.missing.length) {
      replaceText(el, one.source, (span) => {
        span.addClass("ibis-cite", "ibis-unresolved");
        span.setAttr("aria-label", `Not in your libraries: ${one.missing.map((key) => `@${key}`).join(", ")}`);
        span.setText(one.source);
      });
    }
  }
}

/** Replaces the first text of `el`, outside code, that reads `source` exactly. */
function replaceText(el, source, fill) {
  const walker = el.ownerDocument.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (node.parentElement?.closest("code, pre, .ibis-cite")) continue;
    const at = node.data.indexOf(source);
    if (at < 0) continue;
    const rest = node.splitText(at);
    rest.data = rest.data.slice(source.length);
    const span = el.ownerDocument.createElement("span");
    fill(span);
    rest.before(span);
    return true;
  }
  return false;
}

/**
 * In Live Preview, shows each citation as the chosen style prints it, as
 * reading view does, until the cursor or a selection enters it: then its
 * source shows, to edit.
 */
function livePreview(plugin) {
  let view, state;
  try {
    view = require("@codemirror/view");
    state = require("@codemirror/state");
  } catch {
    return null;
  }
  const { editorInfoField, editorLivePreviewField } = require("obsidian");
  plugin.drawn = new WeakMap();
  const arrived = state.StateEffect.define();
  const restyled = state.StateEffect.define();
  // Every open editor reads its note again, in a newly chosen style.
  plugin.restyleEditors = () => {
    plugin.app.workspace.iterateAllLeaves((leaf) => {
      const editor = leaf.view instanceof MarkdownView && leaf.view.editor?.cm;
      if (editor) editor.dispatch({ effects: restyled.of(null) });
    });
  };

  class Citation extends view.WidgetType {
    constructor(one) {
      super();
      this.one = one;
    }
    eq(other) {
      return other.one.source === this.one.source && other.one.note === this.one.note && JSON.stringify(other.one.runs) === JSON.stringify(this.one.runs);
    }
    toDOM() {
      const span = document.createElement("span");
      writtenInto(plugin, span, this.one);
      return span;
    }
    ignoreEvent() {
      return false;
    }
  }

  return view.ViewPlugin.fromClass(
    class {
      constructor(editor) {
        this.ranges = [];
        this.decorations = view.Decoration.none;
        this.ask(editor);
      }

      update(update) {
        if (update.docChanged) {
          // Until Ibis reads the new text, citations an edit touched show as written.
          this.ranges = this.ranges
            .filter((range) => !update.changes.touchesRange(range.from, range.to))
            .map((range) => ({ ...range, from: update.changes.mapPos(range.from, 1), to: update.changes.mapPos(range.to, -1) }));
          this.ask(update.view);
        }
        if (update.transactions.some((tr) => tr.effects.some((effect) => effect.is(restyled)))) this.ask(update.view);
        const fresh = update.transactions.some((tr) => tr.effects.some((effect) => effect.is(arrived)));
        if (fresh || update.docChanged || update.selectionSet || update.viewportChanged || update.startState.field(editorLivePreviewField, false) !== update.state.field(editorLivePreviewField, false)) {
          this.decorations = this.build(update.view);
        }
      }

      ask(editor) {
        clearTimeout(this.waiting);
        this.waiting = setTimeout(async () => {
          const text = editor.state.doc.toString();
          if (!plugin.settings.render || !text.includes("@")) {
            this.ranges = [];
          } else {
            let found;
            try {
              found = await written(plugin, text, editor.state.field(editorInfoField, false)?.file?.path);
            } catch {
              return;
            }
            if (editor.state.doc.toString() !== text) return;
            this.ranges = [];
            for (const one of found.citations) {
              if (!one.source || (!one.runs && !one.missing.length)) continue;
              const line = editor.state.doc.line(one.cited.place.line);
              const from = line.from + unitsBefore(line.text, one.cited.place.column);
              const to = line.from + unitsBefore(line.text, one.cited.end.column);
              this.ranges.push({ from, to, widget: one.runs ? new Citation(one) : null, missing: one.missing });
            }
          }
          editor.dispatch({ effects: arrived.of(null) });
        }, PAUSE_MS * 4);
      }

      build(editor) {
        if (!plugin.settings.render || !editor.state.field(editorLivePreviewField, false)) {
          plugin.drawn.delete(editor);
          return view.Decoration.none;
        }
        const selection = editor.state.selection.ranges;
        const shown = editor.visibleRanges;
        const decorations = [];
        // Citations shown in their style open their own hover card, not the editor's.
        const drawn = [];
        for (const range of this.ranges) {
          // Only what is on screen is drawn; scrolling draws the rest.
          if (!shown.some((one) => one.from <= range.to && one.to >= range.from)) continue;
          // The citation being written shows as it is, unmarked.
          if (selection.some((one) => one.from <= range.to && one.to >= range.from)) continue;
          if (!range.widget) {
            const label = `Not in your libraries: ${range.missing.map((key) => `@${key}`).join(", ")}`;
            decorations.push(view.Decoration.mark({ class: "ibis-unresolved", attributes: { "aria-label": label } }).range(range.from, range.to));
          } else {
            decorations.push(view.Decoration.replace({ widget: range.widget }).range(range.from, range.to));
            drawn.push(range);
          }
        }
        plugin.drawn.set(editor, drawn);
        return view.Decoration.set(decorations, true);
      }

      destroy() {
        clearTimeout(this.waiting);
      }
    },
    { decorations: (value) => value.decorations },
  );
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
    if (plugin.drawn?.get(view)?.some((range) => range.from <= pos && pos <= range.to)) return null;
    const line = view.state.doc.lineAt(pos);
    // A key, or a whole citation, which Live Preview may show in its style.
    const key = keyAt(line.text, pos - line.from);
    const found = key ? { ...key, keys: [key.key] } : citationSpan(line.text, pos - line.from);
    if (!found) return null;
    let records;
    try {
      records = await Promise.all(found.keys.map((one) => lookUp(plugin, one)));
    } catch {
      return null;
    }
    return {
      pos: line.from + found.from,
      end: line.from + found.to,
      above: true,
      create() {
        const dom = createDiv({ cls: "ibis-hover" });
        found.keys.forEach((one, index) => card(dom.createDiv({ cls: "ibis-hover-item" }), one, records[index]));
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
    this.stale = false;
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
    // The reference list in the chosen style; without it, each reference's card.
    let entries = null;
    let zotero = new Set();
    try {
      entries = await noteEntries(this.plugin, note.editor.getValue(), answer.rows, note.file?.path);
      zotero = await zoteroLibraries(this.plugin);
    } catch {
      // An older ibis, or a style it does not have: the cards still show.
    }
    if (asked !== this.asked) return;
    el.empty();
    const missing = answer.rows.filter((row) => row.status === "not-found").length;
    // Worded as the status bar words it.
    const summary = answer.rows.length ? `${answer.rows.length - missing} cited${missing ? ` · ${missing} missing` : ""}` : "This note cites nothing yet.";
    // Obsidian's own pane header: icon buttons with tooltips, as Backlinks and Outline have.
    const head = el.createDiv({ cls: "nav-header ibis-panel-head" });
    const buttons = head.createDiv({ cls: "nav-buttons-container" });
    const button = (icon, label, act) => {
      const one = buttons.createDiv({ cls: "clickable-icon nav-action-button", attr: { "aria-label": label } });
      setIcon(one, icon);
      one.addEventListener("click", act);
    };
    if (entries && entries.length) {
      const text = entries.map((entry) => markdown(entry.runs)).join("\n\n");
      button("copy", "Copy reference list", async () => {
        await navigator.clipboard.writeText(text);
        new Notice("Ibis: reference list copied.");
      });
      button("list-plus", "Insert reference list as text", () => this.plugin.note?.editor?.replaceSelection(`${text}\n`));
    }
    if (!note.editor.getValue().includes(`\`\`\`${BLOCK}`)) {
      button("list-restart", "Insert live reference list", () => this.plugin.note?.editor?.replaceSelection(`\`\`\`${BLOCK}\n\`\`\`\n`));
    }
    el.createDiv({ cls: "ibis-panel-summary", text: summary });
    // Keys no library has come first: they are what needs doing.
    for (const row of answer.rows) {
      if (row.status !== "not-found") continue;
      const item = el.createDiv({ cls: "ibis-reference is-missing" });
      item.createEl("div", { text: row.key ? `@${row.key}` : row.citation.replace(/^@?/, "@") });
      item.createEl("small", { text: "Not in your libraries." });
      this.links(item.createEl("small", { cls: "ibis-links" }), row, false);
    }
    const listed = new Set(answer.rows.filter((row) => row.status === "not-found"));
    for (const entry of entries || []) {
      listed.add(entry.row);
      const item = el.createDiv({ cls: "ibis-reference ibis-entry" });
      runsInto(item.createDiv({ cls: "ibis-entry-text" }), entry.runs);
      this.links(item.createEl("small", { cls: "ibis-links" }), entry.row, zotero.has(entry.row.record.id.library));
    }
    for (const row of answer.rows) {
      if (listed.has(row)) continue;
      const item = el.createDiv({ cls: "ibis-reference" });
      if (row.key) card(item, row.key, row.record);
      else {
        item.createEl("div", { text: row.citation });
        item.createEl("small", { text: row.status === "not-found" ? "Not in your libraries." : "Written out in full." });
      }
      this.links(item.createEl("small", { cls: "ibis-links" }), row, false);
    }
    if (!answer.complete) el.createEl("small", { text: "The note is longer than Ibis reads at once; later citations are not listed." });
  }

  /** A reference's note, Zotero and the lines citing it, as links. */
  links(el, row, inZotero) {
    const parts = [];
    if (row.key && row.record) {
      const open = createEl("a", { text: "note", href: "#" });
      open.addEventListener("click", (event) => {
        event.preventDefault();
        openNote(this.plugin, row.key, row.record.csl || {});
      });
      parts.push(open);
    }
    if (inZotero) {
      const zotero = createEl("a", { text: "Zotero", href: "#" });
      zotero.addEventListener("click", (event) => {
        event.preventDefault();
        openInZotero(this.plugin, row.key);
      });
      parts.push(zotero);
    }
    const lines = createSpan({ text: row.lines.length > 1 ? "lines " : "line " });
    row.lines.forEach((number, index) => {
      if (index) lines.appendText(", ");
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
    parts.push(lines);
    parts.forEach((part, index) => {
      if (index) el.appendText(" · ");
      el.appendChild(part);
    });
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
      await this.plugin.saveSettings();
      this.plugin.restyle();
      this.plugin.refresh(600);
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
      .setName("ibis command")
      .setDesc("Leave empty to use the Ibis app's own, or find it on PATH or where Ibis and Homebrew install it. Kept on this computer only.")
      .addText((text) => text.setPlaceholder("ibis").setValue(settings.command).onChange(save("command")));
    new Setting(containerEl).setName("Citations").setHeading();
    new Setting(containerEl)
      .setName("Suggest references as you type")
      .setDesc("Typing the trigger in a note lists matching references, most cited lately first; Enter writes @ and the citation key. Choose [@ or @@ if another plugin also answers @.")
      .addDropdown((menu) => {
        for (const [value, label] of Object.entries(TRIGGERS)) menu.addOption(value, label);
        menu.setValue(settings.trigger).onChange(save("trigger"));
      })
      .addToggle((toggle) => toggle.setValue(settings.suggest).onChange(save("suggest")));
    const style = new Setting(containerEl)
      .setName("Citation style")
      .setDesc("How notes show citations, and the references panel's list and Insert reference list write them. A note's own csl and lang properties, as Pandoc reads them, take its place in that note.");
    style.addDropdown((menu) => {
      menu.addOption(settings.style, settings.style).setValue(settings.style).onChange(save("style"));
      // The styles Ibis carries, curated ones first, once the command answers.
      this.plugin.engine
        .call("styles", {})
        .then((answer) => {
          menu.selectEl.empty();
          const styles = answer.styles.filter((one) => one.curated);
          if (!styles.some((one) => one.id === settings.style)) styles.unshift({ id: settings.style, title: settings.style });
          for (const one of styles) menu.addOption(one.id, one.title);
          menu.setValue(settings.style);
        })
        .catch(() => {});
    });
    new Setting(containerEl)
      .setName("Show citations in the style")
      .setDesc("In reading view and Live Preview, show each citation as the style prints it in the note, such as (Vale, 2024a, p. 4) or a note's number. The source shows when the cursor enters it.")
      .addToggle((toggle) => toggle.setValue(settings.render).onChange(save("render")));
    new Setting(containerEl).setName("Reference notes").setHeading();
    new Setting(containerEl)
      .setName("Folder")
      .setDesc("Where Open reference note keeps one note for each reference, named by its citation key.")
      .addText((text) => text.setPlaceholder("References").setValue(settings.notes).onChange(save("notes")));
    new Setting(containerEl)
      .setName("Template")
      .setDesc("A note in this vault to start each reference note from, using {{citekey}}, {{title}}, {{authors}}, {{year}}, {{container}}, {{publisher}}, {{doi}}, {{url}}, {{abstract}}, {{type}} and {{date}}. Leave empty for Ibis's own.")
      .addText((text) => text.setPlaceholder("Templates/Reference.md").setValue(settings.template).onChange(save("template")));
  }
}

class IbisPlugin extends Plugin {
  async onload() {
    await this.loadSettings();
    this.found = null;
    this.engine = new Engine(this);
    // For other plugins and scripts: app.plugins.plugins.ibis.api.v1.
    this.api = { v1: api(this) };
    this.addCommand({
      id: "insert-citation",
      name: "Insert citation",
      editorCallback: (editor) => new CiteModal(this, editor).open(),
    });
    this.addCommand({
      id: "edit-citation",
      name: "Edit citation at cursor",
      // Offered only with the cursor in a citation.
      editorCheckCallback: (checking, editor) => {
        const cursor = editor.getCursor("from");
        if (!onCitation(editor.getLine(cursor.line), cursor.ch)) return false;
        if (!checking) editCitation(this, editor);
        return true;
      },
    });
    this.addCommand({
      id: "insert-live-reference-list",
      name: "Insert live reference list",
      editorCallback: (editor) => editor.replaceSelection(`\`\`\`${BLOCK}\n\`\`\`\n`),
    });
    this.addCommand({
      id: "insert-reference-list",
      name: "Insert reference list",
      editorCallback: async (editor, view) => {
        try {
          const text = editor.getValue();
          const { rows } = await cited(this, text);
          const entries = await noteEntries(this, text, rows, view.file?.path);
          if (!entries.length) return new Notice("Ibis: this note cites nothing in your libraries yet.");
          editor.replaceSelection(`${entries.map((entry) => markdown(entry.runs)).join("\n\n")}\n`);
        } catch (error) {
          new Notice(error.message);
        }
      },
    });
    this.addCommand({
      id: "open-reference-note",
      name: "Open reference note",
      callback: () => openNoteAtCursor(this),
    });
    this.addCommand({
      id: "show-references",
      name: "Show references in this note",
      callback: () => this.reveal(),
    });
    this.registerEditorSuggest(new KeySuggest(this));
    // Right-clicking a citation offers to edit it and to open its note.
    this.registerEvent(
      this.app.workspace.on("editor-menu", (menu, editor) => {
        const cursor = editor.getCursor("from");
        const line = editor.getLine(cursor.line);
        if (!onCitation(line, cursor.ch)) return;
        menu.addItem((item) => item.setTitle("Edit citation").setIcon("quote").onClick(() => editCitation(this, editor)));
        const found = keyAt(line, cursor.ch);
        if (found) menu.addItem((item) => item.setTitle(`Open note for @${found.key}`).setIcon("file-text").onClick(() => openNoteAtCursor(this)));
      }),
    );
    // Each note as the chosen style prints it, for the last few texts read.
    this.written = new Map();
    this.registerMarkdownPostProcessor((el, ctx) => renderCitations(this, el, ctx));
    // A live reference list: a code block named ibis-bibliography.
    this.blocks = new Set();
    this.registerMarkdownCodeBlockProcessor(BLOCK, (source, el, ctx) => ctx.addChild(new Bibliography(this, el, source, ctx.sourcePath)));
    const preview = livePreview(this);
    if (preview) this.registerEditorExtension(preview);
    this.addSettingTab(new IbisSettings(this));
    this.registerView(VIEW, (leaf) => new ReferencesView(leaf, this));
    const extension = hover(this);
    if (extension) this.registerEditorExtension(extension);
    // A note that names another style or language in its properties shows in it.
    this.styles = new Map();
    this.registerEvent(this.app.metadataCache.on("changed", (file) => {
      const { style, locale } = noteStyle(this, file.path);
      const now = `${style}\u0000${locale || ""}`;
      const before = this.styles.get(file.path);
      this.styles.set(file.path, now);
      if (before !== undefined && before !== now) {
        this.restyleEditors?.();
        for (const leaf of this.app.workspace.getLeavesOfType("markdown")) {
          if (leaf.view instanceof MarkdownView && leaf.view.file?.path === file.path) leaf.view.previewMode?.rerender(true);
        }
        this.refresh(0);
      }
    }));
    this.registerEvent(this.app.workspace.on("layout-change", () => {
      for (const leaf of this.app.workspace.getLeavesOfType(VIEW)) {
        if (leaf.view instanceof ReferencesView && leaf.view.stale && leaf.view.containerEl.isShown?.() !== false) leaf.view.refresh();
      }
    }));
    // The panel follows the note being written, and its edits once typing pauses.
    this.note = this.app.workspace.getActiveViewOfType(MarkdownView);
    this.registerEvent(this.app.workspace.on("active-leaf-change", (leaf) => {
      if (leaf && leaf.view instanceof MarkdownView && leaf.view !== this.note) {
        this.note = leaf.view;
        this.refresh(0);
      }
    }));
    // A note opened in the same tab keeps its view, so follow the file too.
    this.registerEvent(this.app.workspace.on("file-open", () => {
      const view = this.app.workspace.getActiveViewOfType(MarkdownView);
      if (view) this.note = view;
      this.refresh(0);
    }));
    this.registerEvent(this.app.workspace.on("editor-change", (_editor, info) => {
      if (info === this.note) this.refresh(600);
    }));
    // The status bar counts what the note cites; a click opens the panel.
    this.status = this.addStatusBarItem();
    this.status.addClass("mod-clickable", "ibis-status");
    this.registerDomEvent(this.status, "click", () => this.reveal());
    this.app.workspace.onLayoutReady(() => this.refresh(0));
  }

  /** Shows every open note's citations again, as the style now reads. */
  restyle() {
    this.written.clear();
    for (const block of this.blocks) block.render();
    this.restyleEditors?.();
    this.app.workspace.iterateAllLeaves((leaf) => {
      if (leaf.view instanceof MarkdownView) leaf.view.previewMode?.rerender(true);
    });
  }

  refresh(wait) {
    clearTimeout(this.waiting);
    this.waiting = setTimeout(() => {
      this.count();
      // A hidden panel reads the note again only when it shows.
      for (const leaf of this.app.workspace.getLeavesOfType(VIEW)) {
        if (!(leaf.view instanceof ReferencesView)) continue;
        if (leaf.view.containerEl.isShown?.() === false) leaf.view.stale = true;
        else leaf.view.refresh();
      }
    }, wait);
  }

  /** "4 cited · 1 missing" in the status bar, for the note being written; nothing when it cites nothing. */
  async count() {
    const note = this.note;
    const text = note?.editor?.getValue?.();
    const asked = (this.counted || 0) + 1;
    this.counted = asked;
    let found = null;
    try {
      if (text && text.includes("@")) found = await written(this, text, note.file?.path);
    } catch {
      found = null;
    }
    if (asked !== this.counted || !this.status) return;
    const missing = new Set((found?.citations || []).flatMap((one) => one.missing));
    const works = found?.entries.length || 0;
    if (!works && !missing.size) {
      this.status.empty();
      this.status.hide?.();
      return;
    }
    this.status.show?.();
    this.status.setText(`${works} cited${missing.size ? ` · ${missing.size} missing` : ""}`);
    this.status.toggleClass?.("is-missing", missing.size > 0);
    this.status.setAttr?.("aria-label", "Show references in this note");
    this.status.setAttr?.("data-tooltip-position", "top");
  }

  async reveal() {
    let leaf = this.app.workspace.getLeavesOfType(VIEW)[0];
    if (!leaf) {
      leaf = this.app.workspace.getRightLeaf(false);
      await leaf.setViewState({ type: VIEW, active: true });
    }
    await this.app.workspace.revealLeaf(leaf);
  }

  /** Synced settings from data.json, known keys only; the rest from this computer. */
  async loadSettings() {
    const data = (await this.loadData()) || {};
    this.settings = Object.fromEntries(Object.entries(DEFAULTS).map(([key, value]) => [key, typeof data[key] === typeof value ? data[key] : value]));
    if (!(this.settings.trigger in TRIGGERS)) this.settings.trigger = DEFAULTS.trigger;
    this.settings.command = this.app.loadLocalStorage(LOCAL_COMMAND) || "";
    this.picks = this.app.loadLocalStorage(LOCAL_PICKS) || {};
  }

  async saveSettings() {
    const { command, ...synced } = this.settings;
    this.app.saveLocalStorage(LOCAL_COMMAND, command || null);
    await this.saveData(synced);
  }

  /** Another device changed data.json through sync. */
  async onExternalSettingsChange() {
    await this.loadSettings();
    this.found = null;
    this.engine.stop();
    this.restyle();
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
module.exports.KeySuggest = KeySuggest;
module.exports.picked = picked;
module.exports.remember = remember;
module.exports.bibliography = bibliography;
module.exports.markdown = markdown;
module.exports.written = written;
module.exports.noteStyle = noteStyle;
module.exports.ranked = ranked;
module.exports.blockOptions = blockOptions;
module.exports.blockText = blockText;
module.exports.api = api;
module.exports.onCitation = onCitation;
module.exports.editCitation = editCitation;
module.exports.withoutProperties = withoutProperties;
module.exports.keysIn = keysIn;
module.exports.citationSpan = citationSpan;
