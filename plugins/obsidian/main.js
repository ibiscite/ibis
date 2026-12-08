// SPDX-License-Identifier: MIT
// Ibis for Obsidian: one command searches your references with the `ibis`
// command and inserts the citation where you are writing, in the format Ibis
// uses for Obsidian (Pandoc unless you chose another). Plain JavaScript that
// Obsidian loads as it is, with no build step and no dependencies.
"use strict";

const { Notice, Plugin, PluginSettingTab, Setting, SuggestModal } = require("obsidian");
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
const DEFAULTS = { command: "", file: "", zotero: false };
const NO_MATCHES = "No matching references";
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

/** One search hit as the modal shows it, with what Ibis read off the query's ends. */
function reference(hit, shorthand) {
  const data = hit.item.object.data;
  const csl = data.csl || {};
  const names = (csl.author || csl.editor || []).map((name) => name.family || name.literal).filter(Boolean);
  const year = csl.issued && csl.issued["date-parts"] && csl.issued["date-parts"][0] && csl.issued["date-parts"][0][0];
  return {
    id: data.id,
    fingerprint: hit.item.fingerprints?.cite,
    key: data.citation_keys && data.citation_keys[0] ? data.citation_keys[0].value : null,
    title: csl.title || "Untitled",
    details: [names.length > 2 ? `${names[0]} et al.` : names.join(" and "), year].filter(Boolean).join(", "),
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
      el.createEl("div", { text: `Insert ${this.picks.map(picked).join("; ")}` });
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
      .setName("ibis command")
      .setDesc("Leave empty to find it on PATH or where Ibis and Homebrew install it.")
      .addText((text) => text.setPlaceholder("ibis").setValue(settings.command).onChange(save("command")));
  }
}

module.exports = class IbisPlugin extends Plugin {
  async onload() {
    this.settings = Object.assign({}, DEFAULTS, await this.loadData());
    this.found = null;
    this.engine = new Engine(this);
    this.addCommand({
      id: "insert-citation",
      name: "Insert citation",
      editorCallback: (editor) => new CiteModal(this, editor).open(),
    });
    this.addSettingTab(new IbisSettings(this));
  }

  onunload() {
    this.engine.stop();
  }
};
