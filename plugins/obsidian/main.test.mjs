// The Obsidian API stand-in. crates/ibis-cli/tests/plugins.rs supplies the
// built command.
import "../test-profile.mjs";
import assert from "node:assert/strict";
import { copyFile, mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import Module, { createRequire } from "node:module";
import { homedir, tmpdir } from "node:os";
import { join, sep } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const references = join(here, "../../fixtures/syntax-tools/references.bib");

class Modal {
  constructor(app) {
    this.app = app;
    this.inputEl = { value: "", dispatchEvent() {}, addEventListener() {} };
    this.keys = new Map();
    this.scope = { register: (modifiers, key, action) => this.keys.set([...modifiers, key].join("+"), action) };
  }
  setPlaceholder() {}
  open() { this.opened = true; }
  close() { this.opened = false; this.onClose?.(); }
  onClose() { this.inputEl.value = ""; }
  selectSuggestion(item, event) {
    this.close();
    return this.onChooseSuggestion(item, event);
  }
}
// Obsidian runs the plugin in a window; Node has its timers on globalThis.
globalThis.window ??= globalThis;
const notices = [];
const obsidian = {
  Plugin: class {
    constructor() {
      this.commands = [];
      this.app = {
        workspace: { getActiveViewOfType() { return null; }, on() { return {}; }, getLeavesOfType() { return []; }, iterateAllLeaves() {}, onLayoutReady() {} },
        metadataCache: { on() { return {}; }, getFileCache() { return null; } },
        vault: { on() { return {}; }, getAbstractFileByPath() { return null; } },
        local: {},
        loadLocalStorage(key) { return this.local[key] ?? null; },
        saveLocalStorage(key, value) { this.local[key] = value; },
      };
    }
    addCommand(c) { this.commands.push(c); }
    addSettingTab(tab) { this.settingsTab = tab; }
    registerView() {}
    registerEditorExtension() {}
    registerMarkdownPostProcessor() {}
    registerMarkdownCodeBlockProcessor() {}
    addStatusBarItem() {
      const el = { text: "", shown: true, addClass() {}, empty() { this.text = ""; }, hide() { this.shown = false; }, show() { this.shown = true; }, setText(text) { this.text = text; }, toggleClass() {}, setAttr() {} };
      this.statusEl = el;
      return el;
    }
    registerDomEvent() {}
    registerEditorSuggest(suggest) { this.suggests = [...(this.suggests || []), suggest]; }
    async saveData(data) { this.saved = data; }
    registerEvent() {}
    async loadData() { return this.data; }
  },
  Component: class { load() {} unload() {} },
  ItemView: class {},
  MarkdownRenderChild: class {},
  EditorSuggest: class {
    constructor(app) {
      this.app = app;
      this.keys = new Map();
      this.scope = { register: (modifiers, key, action) => this.keys.set([...modifiers, key].join("+"), action) };
      this.suggestions = { useSelectedItem: (event) => this.selectSuggestion(this.highlighted, event) };
    }
    setInstructions(instructions) { this.instructions = instructions; }
  },
  TFile: class {},
  setIcon(element, icon) { element.icon = icon; },
  normalizePath: (path) => path.replace(/\/+/g, "/").replace(/^\/|\/$/g, "") || "/",
  MarkdownView: class {},
  PluginSettingTab: class { containerEl = {}; },
  Setting: class {
    constructor(el) { this.el = el; }
    setName(name) { this.name = name; return this; }
    addDropdown(setup) {
      setup({
        addOptions: options => {
          for (const [value, text] of Object.entries(options)) this.el.createEl("option", { value, text });
          return this;
        },
      });
      return this;
    }
    addText(setup) { setup(this); return this; }
    addToggle(setup) { setup(this); return this; }
    setValue() { return this; }
    setPlaceholder() { return this; }
    onChange() { return this; }
  },
  SuggestModal: Modal,
  Modal,
  Notice: class { constructor(text) { notices.push(text); } hide() {} },
};
// Obsidian's createFragment, keeping each text and action written into it.
globalThis.createFragment ??= (fill) => {
  const fragment = { text: "", buttons: [], appendText(text) { this.text += text; } };
  fragment.createEl = (tag, { text }) => {
    assert.equal(tag, "button");
    const button = { text, addEventListener(_, act) { this.click = () => !this.disabled && act(); } };
    fragment.text += text;
    fragment.buttons.push(button);
    return button;
  };
  fill(fragment);
  return fragment;
};
const load = Module._load;
let onServer;
const direct = (file, args) => [file, args];
let resolveCommand = direct;
// Obsidian on a phone or tablet has none of Node's own modules.
let phone = false;
Module._load = function (request, ...rest) {
  if (phone && ["child_process", "os", "fs", "path"].includes(request)) throw new Error(`no ${request} on a phone`);
  if (request === "obsidian") return obsidian;
  const loaded = load.call(this, request, ...rest);
  if (request !== "child_process") return loaded;
  return {
    ...loaded,
    execFile(file, args, ...options) {
      return loaded.execFile(...resolveCommand(file, args), ...options);
    },
    spawn(file, args, ...options) {
      const server = loaded.spawn(...resolveCommand(file, args), ...options);
      onServer?.(server);
      return server;
    },
  };
};
const IbisPlugin = createRequire(import.meta.url)("./main.js");

const needsIbis = { skip: !process.env.IBIS && "IBIS is not set" };

// Every plugin's `ibis serve` stops when the tests end, as on Obsidian's unload.
const plugins = [];
after(() => plugins.forEach((plugin) => plugin.onunload()));

async function modal(data, Plugin = IbisPlugin, view) {
  const plugin = new Plugin();
  plugins.push(plugin);
  const { command = process.env.IBIS, ...synced } = data;
  plugin.app.local["ibis-command"] = command;
  plugin.data = synced;
  await plugin.onload();
  // A note holding "See ." with the cursor before the full stop.
  const editor = editorWith("See .", { line: 0, ch: 4 });
  let opened;
  const open = Modal.prototype.open;
  Modal.prototype.open = function () { opened = this; };
  plugin.commands.find((c) => c.id === "insert-citation").editorCallback(editor, view);
  Modal.prototype.open = open;
  return { opened, editor, plugin };
}

// Run the registered CodeMirror view plugins with the note's real insertion
// callbacks. Only an effect may be dispatched outside the editor's own write.
async function liveEditor(t) {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const extensions = [];
  const view = {
    WidgetType: class {},
    ViewPlugin: { fromClass: (type, spec) => ({ type, spec }) },
    Decoration: {
      none: [], set: ranges => ranges,
      mark: attrs => ({ range: (from, to) => ({ ...attrs, from, to }) }),
    },
    hoverTooltip() {},
  };
  const state = {
    StateEffect: { define: () => ({ of(value) { return { value, is: type => type === this }; } }) },
    Transaction: { addToHistory: { of: addToHistory => ({ addToHistory }) } },
  };
  const requireModule = Module._load;
  t.mock.method(Module, "_load", function (name, ...args) {
    if (name === "@codemirror/view") return view;
    if (name === "@codemirror/state") return state;
    return requireModule.call(this, name, ...args);
  });
  t.mock.method(IbisPlugin.prototype, "registerEditorExtension", extension => extensions.push(extension));
  const { opened, editor, plugin } = await modal({ render: false });
  const calls = [];
  const doc = {
    line: n => ({ from: editor.value.split("\n").slice(0, n - 1).reduce((sum, line) => sum + line.length + 1, 0) }),
    sliceString: (from, to) => editor.value.slice(from, to),
    toString: () => editor.value,
  };
  const cm = editor.cm = {
    hasFocus: true, state: { doc, field() {} },
    dispatch(spec) {
      calls.push(spec);
      update({ transactions: [{ effects: [spec.effects] }] });
    },
  };
  const instances = extensions.flat().filter(Boolean).map(({ type, spec }) => ({ value: new type(cm), spec }));
  function update(change) {
    for (const { value } of instances) value.update({ view: cm, startState: cm.state, state: cm.state, transactions: [], ...change });
  }
  const marks = () => instances.flatMap(({ value, spec }) => spec.decorations(value));
  const destroy = () => instances.forEach(({ value }) => value.destroy());
  editor.getLine = line => editor.value.split("\n")[line];
  editor.replaceRange = (text, from, to = from) => {
    editor.apply([{ from, to, text }]);
    update({ docChanged: true });
  };
  editor.setCursor = pos => { editor.selection = pos; };
  t.mock.timers.tick(350); // The initial Live Preview reading.
  calls.length = 0;
  const item = { key: "vale", id: "vale", fingerprint: "invented" };
  plugin.engine.call = async method => method === "choices" ? { cites_as: "pandoc" } : {
    text: "[@vale]", source_health: { status: "ok" }, losses: [], outcomes: [{ outcome: "rendered" }],
  };
  return { opened, editor, plugin, calls, marks, update, destroy, item };
}

test("the picker briefly marks only the inserted citation without another edit, selection or undo step", async t => {
  const { opened, editor, calls, marks, item, destroy } = await liveEditor(t);
  await opened.choose(item);
  assert.equal(editor.value, "See [@vale].");
  assert.deepEqual(marks(), [{ class: "ibis-just-cited", from: 4, to: 11 }]);
  t.mock.timers.tick(1000);
  assert.deepEqual(marks(), []);
  assert.deepEqual(editor.selection, { line: 0, ch: 11 });
  assert.equal(editor.transactions.length, 1);
  assert.equal(calls.length, 2);
  for (const { effects, ...rest } of calls) assert.deepEqual(rest, { annotations: { addToHistory: false } });
  editor.undo();
  assert.equal(editor.value, "See .");
  destroy();
});

test("successive @ picks mark just the new key, then clear on blur, edit or unload", async t => {
  const { editor, plugin, calls, marks, update, destroy } = await liveEditor(t);
  const [suggest] = plugin.suggests;
  editor.value = "Draft\n🌱 @v";
  editor.selection = { line: 1, ch: 5 };
  function add(key) {
    suggest.context = { ...suggest.onTrigger(editor.selection, editor), editor };
    suggest.highlighted = { key };
    suggest.keys.get("Shift+Enter")({ key: "Enter", shiftKey: true });
  }
  add("vale");
  assert.deepEqual(marks(), [{ class: "ibis-just-cited", from: 10, to: 15 }]);
  t.mock.timers.tick(400);
  add("fen");
  t.mock.timers.tick(400);
  assert.equal(editor.value, "Draft\n🌱 [@vale; @fen; @]");
  assert.deepEqual(marks(), [{ class: "ibis-just-cited", from: 17, to: 21 }]);
  editor.cm.hasFocus = false;
  update({ focusChanged: true });
  assert.deepEqual(marks(), []);
  editor.cm.hasFocus = true;
  add("reed");
  assert.equal(marks().length, 1);
  update({ docChanged: true });
  assert.deepEqual(marks(), []);
  add("lake");
  assert.equal(marks().length, 1);
  const before = calls.length;
  plugin.onunload();
  destroy();
  t.mock.timers.tick(1000);
  assert.equal(calls.length, before);
  assert.deepEqual(marks(), []);
});

test("a missing, unfocused or closing view never changes the result of citing", async t => {
  const { editor, opened, calls, item, destroy } = await liveEditor(t);
  editor.cm.hasFocus = false;
  await opened.choose(item);
  assert.equal(editor.value, "See [@vale].");
  assert.equal(calls.length, 0);
  editor.cm.hasFocus = true;
  editor.cm.dispatch = () => { throw new Error("View closed"); };
  const [suggest] = opened.plugin.suggests;
  editor.value = "@v";
  suggest.context = { ...suggest.onTrigger({ line: 0, ch: 2 }, editor), editor };
  suggest.selectSuggestion(item, { key: "Enter" });
  assert.equal(editor.value, "@vale");
  assert.deepEqual(editor.selection, { line: 0, ch: 5 });
  delete editor.cm;
  editor.value = "@v";
  suggest.selectSuggestion(item, { key: "Enter" });
  assert.equal(editor.value, "@vale");
  destroy();
});

for (const command of ["insert-highlights", "quote-from-pdf"]) test(`${command} marks only the citations, leaving quoted words and comments alone`, async t => {
  const { plugin, editor, marks, item, destroy } = await liveEditor(t);
  const answers = {
    attachments: { attachments: [{ id: "pdf", media_type: "application/pdf", text: "available" }] },
    quote: { quote: "Dawn", cite_page: "4" },
    highlights: { highlights: [
      { kind: "highlight", text: "Dawn", page: "4", comment: "Morning" },
      { kind: "highlight", text: "Dusk", page: "9" },
    ] },
  };
  const call = plugin.engine.call;
  plugin.engine.call = async method => answers[method] ?? call(method);
  let dialog;
  t.mock.method(Modal.prototype, "open", function () { dialog = this; });
  await plugin.commands.find(c => c.id === command).editorCallback(editor);
  await dialog.onChooseSuggestion(item);
  await dialog.onChooseSuggestion(command === "insert-highlights" ? {} : answers.quote);
  const cited = marks().map(({ from, to }) => editor.value.slice(from, to));
  assert.deepEqual(cited, command === "insert-highlights" ? ["[@vale]", "[@vale]"] : ["[@vale]"]);
  destroy();
});

test("the picker leaves a changed selection alone and reopens the draft", async () => {
  const { opened, editor } = await modal({ file: references });
  const pick = { key: "vale", id: "vale", fingerprint: "invented" };
  opened.picks.push(pick);
  editor.getCursor = () => ({ line: 0, ch: 0 });
  await opened.link(pick);
  assert.equal(editor.getValue(), "See .");
  assert.equal(opened.opened, true);
  assert.deepEqual(opened.picks, [pick]);
  notices.pop();
});

test("a denied editor write keeps the picker open and concurrent submits write once", async () => {
  const { opened, editor } = await modal({ file: references });
  const pick = { key: "vale", id: "vale", fingerprint: "invented" };
  const transaction = editor.transaction.bind(editor);
  const noticeCount = notices.length;
  editor.transaction = () => { throw new Error("Read only"); };
  await opened.link(pick);
  assert.equal(editor.getValue(), "See .");
  assert.equal(opened.opened, true);
  editor.transaction = transaction;
  await Promise.all([opened.link(pick), opened.link(pick)]);
  assert.equal(editor.getValue(), "See [[vale]].");
  notices.length = noticeCount;
});

test("an editor error after a write leaves its bytes alone on retry", async () => {
  const { opened, editor } = await modal({ file: references });
  const pick = { key: "vale", id: "vale", fingerprint: "invented" };
  const transaction = editor.transaction.bind(editor);
  const noticeCount = notices.length;
  let attempts = 0;
  editor.transaction = (...args) => {
    attempts++;
    transaction(...args);
    throw new Error("Write result unavailable");
  };
  await opened.link(pick);
  await opened.link(pick);
  assert.equal(attempts, 1);
  assert.deepEqual(Buffer.from(editor.getValue()), Buffer.from("See [[vale]]."));
  notices.length = noticeCount;
});

test("picker buttons move and remove chosen references", async () => {
  const { opened } = await modal({ file: references });
  const element = () => ({
    children: [],
    empty() { this.children = []; },
    setAttr(name, value) { this[name] = value; },
    createEl(_tag, { attr } = {}) {
      const child = Object.assign(element(), attr);
      this.children.push(child);
      return child;
    },
    createDiv() { return this.createEl(); },
    addEventListener(name, handler) { this[name] = handler; },
    focus() { this.focused = true; },
  });
  const head = element();
  opened.headEl = head;
  opened.preview = () => {};
  opened.picks = [
    { key: "vale", title: "Invented lanterns" },
    { key: "dale", title: "Invented meadows" },
  ];
  opened.show();
  const button = (index, icon) => head.children[0].children[index].children.find((child) => child.icon === icon);
  assert.equal(button(0, "chevron-right")["aria-label"], "Move Later");
  button(0, "chevron-right").click();
  assert.deepEqual(opened.picks.map(({ key }) => key), ["dale", "vale"]);
  assert.equal(head.children[0].children[1].children[0].focused, true);
  assert.equal(button(1, "chevron-left")["aria-label"], "Move Earlier");
  assert.equal(button(1, "x")["aria-label"], "Remove \u2068Invented lanterns\u2069");
  button(1, "x").click();
  assert.deepEqual(opened.picks.map(({ key }) => key), ["dale"]);
});

test("searching and choosing inserts the citation in Obsidian's format", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { opened, editor } = await modal({ file: references });
  const found = await opened.getSuggestions("synthetic signals");
  const rendered = [];
  // An element that keeps the text written into it, at any depth.
  const element = () => {
    const make = (_, options = {}) => {
      if (options.text) rendered.push(options.text);
      return element();
    };
    return { createEl: make, createDiv: (options) => make("div", options), createSpan: (options) => make("span", options), addClass() {} };
  };
  opened.renderSuggestion(found[0], element());
  assert.deepEqual(rendered, ["Synthetic signals", "\u2068Taylor\u2069 and \u2068Dale\u2069, 2026", "Imaginary Press", "taylor2026"]);
  await opened.onChooseSuggestion(found[0]);
  assert.equal(editor.value, "See [@taylor2026].");
});

test("a title's formatting marks never show, in the list, a card or a reference note", { skip: !process.env.IBIS && "IBIS is not set" }, async (t) => {
  const folder = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const file = join(folder, "marks.bib");
  await writeFile(file, "@article{vale2024, title = {An {iPhone} in the \\emph{Lantern} archive with H\\textsubscript{2}O}, author = {Vale, Ada}, year = {2024}}\n");
  const { plugin, opened } = await modal({ file });
  const title = "An iPhone in the Lantern archive with H2O";
  assert.equal((await opened.getSuggestions("lantern archive"))[0].title, title);
  const { rows: [{ record }] } = await IbisPlugin.cited(plugin, "See [@vale2024].");
  assert.equal(record.csl.title, title);
  assert.equal(IbisPlugin.fields("vale2024", record.csl).title, title);
});

test("citations use the desktop app format or the Flatpak's writing", { skip: !process.env.IBIS && "IBIS is not set" }, async (t) => {
  const config = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  const previousConfig = process.env.IBIS_CONFIG_DIR;
  await writeFile(join(config, ".ibis-test-profile"), "", { flag: "wx" });
  process.env.IBIS_CONFIG_DIR = config;
  t.after(async () => {
    if (previousConfig === undefined) delete process.env.IBIS_CONFIG_DIR;
    else process.env.IBIS_CONFIG_DIR = previousConfig;
    resolveCommand = direct;
    await rm(config, { recursive: true, force: true });
  });
  const profile = join(config, process.platform === "darwin" ? "com.ibiscite.ibis.native" : "com.ibiscite.ibis.nightly");
  await mkdir(profile);
  await writeFile(join(profile, "settings.json"), JSON.stringify({
    schema_version: 2,
    app_outputs: [
      { app: { system: "macos", id: "md.obsidian" }, output: process.platform === "linux" ? "pandoc" : "apa" },
      { app: { system: "windows", id: "obsidian.exe" }, output: "apa" },
      { app: { system: "linux", id: "obsidian" }, output: "apa" },
      { app: { system: "linux", id: "md.obsidian.obsidian" }, output: "pandoc" },
    ],
    writings: [{ name: "Examples", format: "modern-language-association" }],
    writing_apps: { "linux:md.obsidian.obsidian": "Examples" },
  }));
  const native = await modal({ file: references });
  const [item] = await native.opened.getSuggestions("synthetic signals");
  await native.opened.onChooseSuggestion(item);
  assert.equal(native.editor.value, "See (Taylor & Dale, 2026).");
  native.plugin.onunload();
  if (process.platform !== "linux") return;

  // Reload as Obsidian from Flathub. Only the host bridge is stood in for:
  // PATH fails with exit 1, then Ibis answers from the host's .deb install.
  const require = createRequire(import.meta.url);
  const main = require.resolve("./main.js");
  const desktop = Module._cache[main];
  const previousFlatpak = process.env.FLATPAK_ID;
  let FlatpakPlugin;
  try {
    delete Module._cache[main];
    process.env.FLATPAK_ID = "md.obsidian.Obsidian";
    FlatpakPlugin = require(main);
  } finally {
    Module._cache[main] = desktop;
    if (previousFlatpak === undefined) delete process.env.FLATPAK_ID;
    else process.env.FLATPAK_ID = previousFlatpak;
  }
  const hostIbis = "/usr/lib/ibis-nightly/ibis";
  const launches = [];
  resolveCommand = (file, [where, command, ...args]) => {
    launches.push([file, where, command, args[0]]);
    return command === hostIbis ? [process.env.IBIS, args] : [process.execPath, ["-e", "process.exit(1)"]];
  };
  const flatpak = await modal({ file: references, command: "" }, FlatpakPlugin);
  const [selected] = await flatpak.opened.getSuggestions("synthetic signals");
  await flatpak.opened.onChooseSuggestion(selected);
  assert.equal(flatpak.editor.value, "See (Taylor and Dale).");
  assert.deepEqual(launches, [
    ["flatpak-spawn", "--host", "ibis", "--version"],
    ["flatpak-spawn", "--host", join(homedir(), ".local", "bin", "ibis"), "--version"],
    ["flatpak-spawn", "--host", "/usr/local/bin/ibis", "--version"],
    ["flatpak-spawn", "--host", "/usr/bin/ibis", "--version"],
    ["flatpak-spawn", "--host", hostIbis, "--version"],
    ["flatpak-spawn", "--host", hostIbis, "serve"],
    // The project chosen for Obsidian also gets the reference in its file.
    ["flatpak-spawn", "--host", hostIbis, "cite"],
  ]);
  flatpak.plugin.onunload();
});

test("a DOI, arXiv ID or ISBN typed whole is offered for looking up", () => {
  const { identifierIn } = IbisPlugin;
  assert.equal(identifierIn("10.5555/lantern.2026"), "10.5555/lantern.2026");
  // A link goes to Ibis whole, with what follows the DOI in it.
  for (const link of ["https://doi.org/10.5555/lantern.2026", "https://dx.doi.org/10.5555/lantern.2026?from=mail#top"]) assert.equal(identifierIn(` ${link}. `), link);
  assert.equal(identifierIn("doi: 10.5555/lantern.2026"), "10.5555/lantern.2026");
  assert.equal(identifierIn("arXiv:2601.01234v2"), "arXiv:2601.01234v2");
  assert.equal(identifierIn("https://arxiv.org/abs/2601.01234"), "arXiv:2601.01234");
  assert.equal(identifierIn("978-0-00-000000-2"), "ISBN 9780000000002");
  assert.equal(identifierIn("ISBN 000000000X"), "ISBN 000000000X");
  for (const words of ["vale lanterns", "vale 2026 p 12", "12345", "see 10.5555/lantern.2026"]) assert.equal(identifierIn(words), null, words);
  assert.match(IbisPlugin.onlineProblem({ message: "x", data: { reason: "online-actions-off" } }), /Online actions/);
  assert.equal(IbisPlugin.onlineProblem({ message: "Ibis: no record for that DOI.", data: { reason: "online-not-found" } }), "Ibis: no record for that DOI.");
});

test("a DOI no library has is looked up, shown, added on yes, and found again", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { opened, plugin } = await modal({ file: references });
  const found = await opened.getSuggestions("10.5555/nowhere.2026");
  assert.deepEqual(found, [{ lookup: "10.5555/nowhere.2026" }]);
  // Ibis answers the lookup and the addition; nothing reaches the network or the fixture.
  const calls = [];
  const record = { DOI: "10.5555/nowhere.2026", title: "Nowhere" };
  plugin.engine.call = async (method, params) => {
    calls.push([method, params]);
    if (method === "lookup") return { record, citation: "Nowhere (2026)" };
    if (params.confirm) return { destination: "bibtex", key: "nowhere2026", record: {}, undo: { addition: "a" } };
    return { destination: "preview", preview: { contents: "@article{nowhere2026}", changes: { file: "~/Invented/references.bib", confirm: "f".repeat(64), apply: "Apply 1 Change" } } };
  };
  const open = Modal.prototype.open;
  let shown = null;
  Modal.prototype.open = function () {
    if (this.preview?.contents) {
      shown = this.preview.contents;
      this.done(true);
    }
  };
  opened.inputEl.dispatchEvent = () => {};
  await opened.onChooseSuggestion(found[0]);
  Modal.prototype.open = open;
  assert.equal(shown, "@article{nowhere2026}");
  assert.deepEqual(calls.map(([method, params]) => [method, params.destination?.kind, !!params.confirm]), [
    ["lookup", undefined, false],
    ["add", "bibtex", false],
    ["add", "bibtex", true],
  ]);
  assert.equal(calls[1][1].destination.path, references);
  assert.equal(opened.inputEl.value, "nowhere2026");
  assert.equal(notices.at(-1).text, "Added \u2068@nowhere2026\u2069 to \u2068~/Invented/references.bib\u2069. Undo");
  notices.length = 0;
});

test("words typed from a reference's PDF go in quoted, cited with their printed page", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const notebook = join(here, "../../fixtures/native-macos/Tidal Notebook.bib");
  const plugin = new IbisPlugin();
  plugins.push(plugin);
  plugin.app.local["ibis-command"] = process.env.IBIS;
  plugin.data = { file: notebook };
  await plugin.onload();
  // The cursor on the key in "As @tidal-notebook writes: ."
  const editor = {
    value: "As @tidal-notebook writes: .",
    end: 27,
    getCursor(side) { return { line: 0, ch: side === "to" ? this.end : 6 }; },
    getLine() { return this.value; },
    getValue() { return this.value; },
    replaceRange(text, from, to = from) { this.value = this.value.slice(0, from.ch) + text + this.value.slice(to.ch); },
  };
  let opened;
  const open = Modal.prototype.open;
  Modal.prototype.open = function () { opened = this; };
  await plugin.commands.find((c) => c.id === "quote-from-pdf").editorCallback(editor);
  Modal.prototype.open = open;
  assert.ok(opened instanceof IbisPlugin.QuoteModal, "the reference under the cursor is quoted without a search");
  const found = await opened.getSuggestions("each tide rewrote the edge of the harbour");
  assert.equal(found[0].quote, "Each tide rewrote the edge of the harbour");
  assert.equal(found[0].cite_page, "42");
  editor.end = 12;
  await opened.onChooseSuggestion(found[0]);
  assert.equal(editor.value, "As @tidal-notebook writes: .");
  notices.pop();
  // The cursor still on the citation: the quotation goes after it, never into its key.
  const quoted = "“Each tide rewrote the edge of the harbour” [@tidal-notebook, p. 42]";
  for (const [before, after] of [["As @tidal-notebook", " writes."], ["See [see @tidal-notebook, p. 3]", "."],
    ["See [[@tidal-notebook]]", "."], ["As @tidal-notebook [p. 3]", " writes."]]) {
    for (const at of [before.indexOf("@") + 1, before.indexOf("@") + 4, before.length - (before.endsWith("]") ? 1 : 0)]) {
      Object.assign(editor, { value: before + after, end: at });
      editor.getCursor = () => ({ line: 0, ch: at });
      Modal.prototype.open = function () { opened = this; };
      await plugin.commands.find((c) => c.id === "quote-from-pdf").editorCallback(editor);
      Modal.prototype.open = open;
      if (!(opened instanceof IbisPlugin.QuoteModal)) continue;
      await opened.onChooseSuggestion(found[0]);
      assert.equal(editor.value, `${before} ${quoted}${after}`);
    }
  }
  Object.assign(editor, { value: "As @tidal-notebook writes: .", end: 27 });
  editor.getCursor = (side) => ({ line: 0, ch: side === "to" ? 27 : 6 });
  Modal.prototype.open = function () { opened = this; };
  await plugin.commands.find((c) => c.id === "quote-from-pdf").editorCallback(editor);
  Modal.prototype.open = open;
  await opened.onChooseSuggestion(found[0]);
  assert.equal(editor.value, "As @tidal-notebook writes: “Each tide rewrote the edge of the harbour” [@tidal-notebook, p. 42].");
});

test("a reused citation key leaves the note alone", { skip: !process.env.IBIS && "IBIS is not set" }, async (t) => {
  const temp = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  t.after(() => rm(temp, { recursive: true, force: true }));
  const file = join(temp, "invented.bib");
  await writeFile(file, "@book{reused,title={Invented one},author={Alpha, A},year={2020}}\n");
  const { opened, editor, plugin } = await modal({ file });
  const [selected] = await opened.getSuggestions("Invented one");
  assert.equal(selected.key, "reused");

  await writeFile(file, "@book{reused,title={Invented two},author={Beta, A},year={2021}}\n@misc{broken,title={Missing brace}\n");
  while ((await plugin.engine.call("libraries", { action: "list" })).source_health.status === "ok") await new Promise((done) => setTimeout(done, 50));
  await opened.onChooseSuggestion(selected);
  assert.equal(editor.value, "See .");
  assert.match(notices.pop(), /changed while citing.*try again/i);
});

test("a note edited while citing is left alone", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { opened, editor } = await modal({ file: references });
  const [found] = await opened.getSuggestions("synthetic signals");
  editor.value = "Something else.";
  await opened.onChooseSuggestion(found);
  assert.equal(editor.value, "Something else.");
  assert.match(notices.pop(), /note changed/);
});

test("a different note with identical text is left alone", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const view = { file: { path: "Draft.md" } };
  const { opened, editor, plugin } = await modal({ file: references }, IbisPlugin, view);
  const [found] = await opened.getSuggestions("synthetic signals");
  view.file = { path: "Other draft.md" };
  await opened.onChooseSuggestion(found);
  assert.equal(editor.value, "See .");
  assert.deepEqual(plugin.picks, {});
  assert.match(notices.pop(), /note changed/);
});

test("an older search never replaces a newer one", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { opened } = await modal({ file: references });
  // Obsidian shows whichever answer arrives last.
  let shown;
  const show = (found) => { shown = found; };
  await Promise.all([opened.getSuggestions("invented").then(show), opened.getSuggestions("synthetic").then(show)]);
  assert.equal(shown[0].key, "taylor2026");
  // Clearing the field while a search runs leaves it empty when that search answers.
  await Promise.all([opened.getSuggestions("synthetic").then(show), opened.getSuggestions("").then(show)]);
  assert.deepEqual(shown, []);
});

test("the plugin speaks Obsidian's language, with English for any word a translation lacks", async () => {
  // The generated table with a French language added, as gen.mjs would write one.
  const source = (await readFile(join(here, "main.js"), "utf8")).replace("\n// End of generated words.",
    '\nLANGUAGES.fr = "fr";\nWORDS.fr = { ...WORDS["en-US"], insertCitation: "Insérer une citation", openNoteFor: "Ouvrir la note de {key}" };\n// End of generated words.');
  const folder = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  try {
    const names = {};
    for (const language of ["fr", "de"]) {
      const path = join(folder, `${language}.js`);
      await writeFile(path, source);
      obsidian.getLanguage = () => language;
      const Plugin = createRequire(import.meta.url)(path);
      const plugin = new Plugin();
      plugins.push(plugin);
      await plugin.onload();
      names[language] = Object.fromEntries(plugin.commands.map((command) => [command.id, command.name]));
    }
    assert.equal(names.fr["insert-citation"], "Insérer une citation");
    assert.equal(names.fr["edit-citation"], "Edit citation at cursor", "the table carries English for a word French lacks");
    assert.equal(names.de["insert-citation"], "Insert citation", "a language Ibis lacks falls back to English");
  } finally {
    delete obsidian.getLanguage;
    await rm(folder, { recursive: true, force: true });
  }
});

test("Obsidian shows one preview line in settings only for machine translations", async (t) => {
  const require = createRequire(import.meta.url);
  const main = require.resolve("./main.js");
  const original = Module._cache[main];
  t.after(() => {
    delete obsidian.getLanguage;
    delete obsidian.Platform;
    Module._cache[main] = original;
  });
  // The languages the engine offers here. While the drafts rest, there are none.
  const offered = JSON.parse(/^const LANGUAGES = (\{[^}]*\});$/m.exec(await readFile(main, "utf8"))[1]);
  for (const isDesktopApp of [true, false]) {
    obsidian.Platform = { isDesktopApp };
    for (const language of ["en", "ar", "es", "ja", "zh"]) {
      delete Module._cache[main];
      obsidian.getLanguage = () => language;
      const Plugin = require(main);
      const plugin = new Plugin();
      await plugin.onload();
      plugins.push(plugin);
      const groups = plugin.settingsTab?.getSettingDefinitions() ?? [];
      const preview = groups.filter((group) => group.id === "language");
      assert.equal(preview.length, Object.hasOwn(offered, language) ? 1 : 0, language);
      if (!isDesktopApp) assert.equal(groups.length, preview.length);
    }
  }
});

test("a missing command says how to install it", async () => {
  const { opened } = await modal({ command: join(here, "no-such-ibis") });
  assert.deepEqual(await opened.getSuggestions("anything"), []);
  assert.match(opened.emptyStateText, /ibis command wasn’t found/);
  assert.deepEqual(notices, []);
});

test("a page and a signal typed after the search go into the citation", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { opened, editor } = await modal({ file: references });
  const [found] = await opened.getSuggestions("see synthetic signals p 12");
  assert.equal(found.key, "taylor2026");
  assert.deepEqual([found.prefix, found.typed], ["see", "p 12"]);
  await opened.onChooseSuggestion(found);
  assert.equal(editor.value, "See [see @taylor2026, p. 12].");
});

test("references added one by one are cited together, in order", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { opened, editor } = await modal({ file: references });
  const [first] = await opened.getSuggestions("invented data");
  opened.add(first);
  assert.equal(opened.inputEl.value, "");
  const [second] = await opened.getSuggestions("synthetic signals pp. 3-4");
  await opened.onChooseSuggestion(second);
  assert.equal(editor.value, "See [@dale2025; @taylor2026, pp. 3-4].");
});

test("an empty search that answers late keeps the results already shown", async () => {
  const { opened, plugin } = await modal({ file: references });
  let answer;
  const slow = new Promise((resolve) => (answer = resolve));
  plugin.lately = slow;
  plugin.engine.call = async () => ({ hits: [{ item: { object: { data: { csl: { title: "Invented Lanterns" } } } } }] });
  const empty = opened.getSuggestions("");
  const typed = await opened.getSuggestions("lanterns");
  assert.equal(typed[0].title, "Invented Lanterns");
  answer([]);
  assert.equal(await empty, typed);
});

test("Obsidian citation choices leave composition keys and the draft alone", async () => {
  const { opened, plugin } = await modal({ file: references });
  const [suggest] = plugin.suggests;
  const item = { id: "invented", fingerprint: "invented", key: "dale2025" };
  opened.opened = true;
  opened.picks.push(item);
  opened.chooser = { values: [{ ...item, key: "taylor2026" }], selectedItem: 0 };
  const event = { key: "Enter", isComposing: true, preventDefault() { this.prevented = true; } };
  opened.keys.get("Shift+Enter")(event);
  assert.equal(event.prevented, undefined);
  assert.deepEqual(opened.picks, [item]);
  opened.keys.get("Backspace")({ ...event, key: "Backspace" });
  assert.deepEqual(opened.picks, [item]);
  await opened.selectSuggestion(null, event);
  assert.equal(opened.opened, true);

  // Enter on a button above the list presses that button.
  let pressed = 0;
  opened.inputEl.ownerDocument = { activeElement: { tagName: "BUTTON", click: () => pressed++ } };
  await opened.selectSuggestion(null, { key: "Enter" });
  assert.deepEqual([pressed, opened.opened], [1, true]);

  const editor = { cm: { composing: true }, getLine: () => "See @synt" };
  assert.equal(suggest.onTrigger({ line: 0, ch: 9 }, editor), null);
});

test("searches are answered by one running ibis, stopped on unload", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { opened, plugin } = await modal({ file: references });
  await opened.getSuggestions("synthetic");
  const running = plugin.engine.child;
  assert.ok(running && running.pid);
  await opened.getSuggestions("invented");
  assert.equal(plugin.engine.child, running);
  plugin.onunload();
  assert.equal(plugin.engine.child, null);
});

test("searches fired together while the command is still being found start one ibis", { timeout: 15_000, skip: !process.env.IBIS && "IBIS is not set" }, async (t) => {
  const temp = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  const servers = new Map();
  onServer = (server) => servers.set(server, new Promise((resolve) => server.once("close", resolve)));
  // On Windows, the ZIP is found without a PATH entry. Elsewhere use PATH.
  const discovered = process.platform === "win32" ? join(process.env.LOCALAPPDATA, "Programs", "Ibis", "ibis.exe") : "ibis";
  resolveCommand = (file, args) => [file === discovered ? process.env.IBIS : join(temp, "missing-ibis"), args];
  t.after(async () => {
    onServer = undefined;
    resolveCommand = direct;
    for (const [server, closed] of servers) {
      if (server.exitCode === null && server.signalCode === null) server.kill();
      await closed;
    }
    await rm(temp, { recursive: true, force: true });
  });
  const file = join(temp, "only-here.bib");
  await copyFile(references, file);
  const { opened, plugin } = await modal({ command: "", file });
  const [one, two] = await Promise.all([opened.getSuggestions("synthetic"), plugin.engine.call("search", { query: "invented", limit: 1 })]);
  assert.equal(one[0].key, "taylor2026");
  assert.equal(two.hits.length, 1);
  assert.equal(plugin.found, discovered);
  assert.equal(servers.size, 1);
  const closed = servers.get(plugin.engine.child);
  assert.ok(closed);
  plugin.onunload();
  await closed;
});

test("a citation is edited in one Obsidian transaction, keeping its pages and surrounding text", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const line = "灯 🏮 See [see @taylor2026, p. 12; @dale2025] now.";
  const editor = editorWith(`# Notes\n\nFirst paragraph [@dale2025].\n\n${line}`, { line: 4, ch: line.indexOf("@dale") + 2 });
  let opened;
  const open = Modal.prototype.open;
  Modal.prototype.open = function () { opened = this; };
  await IbisPlugin.editCitation(plugin, editor);
  Modal.prototype.open = open;
  assert.ok(opened, notices.at(-1));
  assert.deepEqual(opened.picks.map(IbisPlugin.picked), ["see @taylor2026, Page 12", "@dale2025"]);
  const ui = [];
  let focused;
  function element(tag, options = {}) {
    const node = {
      ...options, tag,
      createEl: element,
      createDiv: (options) => element("div", options),
      createSpan: (options) => element("span", options),
      appendText() {},
      setText() {},
      empty() { ui.length = 0; },
      addEventListener(event, action) { this[event] = action; },
      focus() { focused = this; },
    };
    ui.push(node);
    return node;
  }
  opened.headEl = element("div");
  opened.show();
  const chip = ui.find((el) => el.tag === "button" && el.text === "@dale2025");
  const removeLabel = `Remove \u2068${opened.picks[1].title}\u2069`;
  assert.ok(ui.some((el) => el.tag === "button" && el.attr["aria-label"] === removeLabel));
  assert.ok(!ui.some((el) => el.type === "radio"), "the search shows no details");
  chip.click();
  assert.equal(focused.attr["aria-label"], "Page or place");
  assert.ok(!ui.some((el) => el.text === "Link to Its Note"), "two references have no one note");
  // The author is in one place: choosing one leaves the others.
  const [brackets, sentence, none] = ui.filter((el) => el.type === "radio");
  assert.deepEqual([brackets.checked, sentence.checked, none.checked], [true, false, false]);
  sentence.change();
  none.change();
  assert.deepEqual([opened.picks[1].narrative, opened.picks[1].suppress], [false, true]);
  brackets.change();
  assert.deepEqual([opened.picks[1].narrative, opened.picks[1].suppress], [false, false]);
  assert.ok(ui.some((el) => el.tag === "option" && el.value === "page" && el.text === "Page"));
  const move = (label) => ui.filter((el) => el.tag === "button" && el.attr["aria-label"] === label);
  assert.equal(move("Move Later").length, 1, "the last reference cannot move later");
  move("Move Earlier")[0].click();
  assert.equal(focused.text, "@dale2025");
  const [update] = await opened.getSuggestions("");
  opened.inputEl.value = "discarded search";
  await opened.onChooseSuggestion(update);
  assert.equal(opened.inputEl.value, "");
  assert.equal(editor.value.split("\n")[4], "灯 🏮 See [@dale2025; see @taylor2026, p. 12] now.");
  assert.equal(editor.transactions.length, 1);
  assert.deepEqual(editor.getCursor(), { line: 4, ch: editor.value.split("\n")[4].indexOf(" now.") });
  editor.undo();
  assert.equal(editor.value, `# Notes\n\nFirst paragraph [@dale2025].\n\n${line}`);

  // Outside a citation nothing opens; every part of one is kept as it was.
  const edit = async (text, ch) => {
    const note = editorWith(text, { line: 0, ch });
    opened = null;
    Modal.prototype.open = function () { opened = this; };
    await IbisPlugin.editCitation(plugin, note);
    Modal.prototype.open = open;
    if (opened) await opened.onChooseSuggestion((await opened.getSuggestions(""))[0]);
    assert.equal(note.transactions.length, 0);
    return note.value;
  };
  assert.equal(await edit("No citation here.", 3), "No citation here.");
  assert.equal(opened, null);
  for (const text of [
    "As [@dale2025, p. 4, emphasis added].",
    "As @dale2025 says.",
    "As [see -@dale2025, ch. 2].",
    "As @dale2025 [ch. 2] says.",
  ]) {
    assert.equal(await edit(text, 6), text);
  }
});

test("typing @ suggests references and writes the key", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const [suggest] = plugin.suggests;
  const line = (text) => ({ getLine: () => text });
  assert.equal(suggest.onTrigger({ line: 0, ch: 9 }, line("mail a@b.")), null);
  // Code and front matter start no citation.
  const note = (...lines) => ({ getLine: (n) => lines[n] });
  assert.equal(suggest.onTrigger({ line: 0, ch: 5 }, note("`x @d")), null);
  assert.equal(suggest.onTrigger({ line: 2, ch: 4 }, note("Text", "```", "x @d")), null);
  assert.equal(suggest.onTrigger({ line: 1, ch: 11 }, note("---", "author: @me", "---")), null);
  assert.ok(suggest.onTrigger({ line: 4, ch: 4 }, note("---", "a: 1", "---", "", "x @d")));
  const context = { ...suggest.onTrigger({ line: 0, ch: 11 }, line("See [-@synt")), editor: line("See [-@synt") };
  assert.deepEqual([context.start.ch, context.query], [6, "synt"]);
  const [found] = await suggest.getSuggestions(context);
  assert.equal(found.key, "taylor2026");
  let value = "See [-@synt";
  suggest.context = { ...context, editor: { replaceRange(text, from, to) { value = value.slice(0, from.ch) + text + value.slice(to.ch); }, setCursor() {}, getLine() { return value; } } };
  suggest.selectSuggestion(found);
  assert.equal(value, "See [-@taylor2026");
  // The key just chosen does not open the list again; typing on does.
  assert.equal(suggest.onTrigger({ line: 0, ch: 17 }, line(value)), null);
  assert.ok(suggest.onTrigger({ line: 0, ch: 18 }, line(`${value}x`)));
  assert.deepEqual(Object.keys(plugin.picks), ["taylor2026"]);
  assert.equal(plugin.app.local["ibis-picks"].taylor2026.count, 1);
  const lately = await suggest.getSuggestions({ ...suggest.onTrigger({ line: 0, ch: 1 }, line("@")), editor: line("@") });
  assert.deepEqual(lately.map((item) => item.key), ["taylor2026"]);
  // A key no library holds any more is left out; the later of two cited once comes first.
  plugin.picks.taylor2026.last -= 1000;
  await IbisPlugin.remember(plugin, [{ key: "gone2020" }, { key: "dale2025" }]);
  const again = await suggest.getSuggestions({ ...suggest.onTrigger({ line: 0, ch: 1 }, line("@")), editor: line("@") });
  assert.deepEqual(again.map((item) => item.key), ["dale2025", "taylor2026"]);
  // A citation does not offer the works it already holds.
  const second = line("[@dale2025, p. 4; @]");
  const others = await suggest.getSuggestions({ ...suggest.onTrigger({ line: 0, ch: 19 }, second), editor: second });
  assert.deepEqual(others.map((item) => item.key), ["taylor2026"]);
});

test("Enter and its three partners after @", async () => {
  const { KeySuggest } = IbisPlugin;
  // `|` is the cursor, before the press and after it.
  const press = (keys, text, { trigger = "@", key = "vale2024", ...event } = {}) => {
    const app = { workspace: { getActiveViewOfType: () => null } };
    // Opening a paper runs no real Ibis here.
    const plugin = { app, picks: {}, settings: { suggest: true, trigger }, found: "no-ibis-here" };
    const suggest = new KeySuggest(plugin);
    let value = text.replace("|", ""), cursor = { line: 0, ch: text.indexOf("|") };
    const editor = {
      getLine: () => value,
      replaceRange(added, from, to) { value = value.slice(0, from.ch) + added + value.slice(to.ch); },
      setCursor(at) { cursor = at; },
    };
    suggest.context = { ...suggest.onTrigger(cursor, editor), editor };
    suggest.highlighted = { key };
    const pressed = { key: "Enter", shiftKey: keys === "Shift+Enter", ...event };
    if (keys === "Enter") suggest.selectSuggestion(suggest.highlighted, pressed);
    else suggest.keys.get(keys)(pressed);
    return { text: `${value.slice(0, cursor.ch)}|${value.slice(cursor.ch)}`, asks: !!suggest.onTrigger(cursor, editor) };
  };
  for (const [keys, before, after] of [
    ["Enter", "As @va| says", "As @vale2024| says"],
    ["Enter", "As [@va|]", "As [@vale2024|]"],
    ["Shift+Enter", "As @va|.", "As [@vale2024; @|]."],
    ["Shift+Enter", "As [@fen2023; @va|].", "As [@fen2023; @vale2024; @|]."],
    ["Shift+Enter", "As [@va|, p. 4].", "As [@vale2024, p. 4; @|]."],
    ["Shift+Enter", "- [ ] @va|", "- [ ] [@vale2024; @|]"],
    // Opening the paper writes nothing.
    ["Mod+Enter", "As @va|.", "As @va|."],
    // The details are read from a whole citation.
    ["Alt+Enter", "As @va|.", "As @vale2024|."],
    ["Alt+Enter", "As [@va|]", "As [@vale2024|]"],
    ["Alt+Enter", "As [@va|", "As [@vale2024|]"],
  ]) {
    const result = press(keys, before);
    assert.equal(result.text, after, `${keys} in ${before}`);
    // Only Shift+Enter asks for another, and opening the paper leaves the list up.
    assert.equal(result.asks, ["Shift+Enter", "Mod+Enter"].includes(keys), `${keys} in ${before}`);
  }
  assert.deepEqual(press("Shift+Enter", "As @@va|", { trigger: "@@" }), { text: "As [@vale2024; @@|]", asks: true });
  // An input method's own Enter writes nothing.
  assert.equal(press("Shift+Enter", "As @va|", { isComposing: true }).text, "As @va|");
  // Nor does a key held down.
  assert.equal(press("Shift+Enter", "As @va|", { repeat: true }).text, "As @va|");
});

test("Enter and its three partners in the search", async () => {
  const { opened } = await modal({ file: references });
  const item = { id: "invented", fingerprint: "invented", key: "taylor2026" };
  const search = opened.inputEl;
  const page = { tagName: "INPUT", type: "text" };
  search.ownerDocument = { activeElement: search };
  search.focus = () => { search.ownerDocument.activeElement = search; };
  opened.chooser = { values: [item], selectedItem: 0 };
  const press = (keys, event) => opened.keys.get(keys)({ key: "Enter", preventDefault() {}, ...event });
  const chosen = () => [opened.picks.map((pick) => pick.key), opened.openChip];

  // Alt+Enter chooses the reference and opens its details; a held key does nothing.
  assert.equal(press("Alt+Enter", { repeat: true }), false);
  assert.deepEqual(chosen(), [[], -1]);
  press("Alt+Enter");
  assert.deepEqual(chosen(), [["taylor2026"], 0]);
  // In the details, Shift+Enter and Alt+Enter keep the change and go back to the search.
  for (const keys of ["Shift+Enter", "Alt+Enter"]) {
    opened.openChip = 0;
    search.ownerDocument.activeElement = page;
    press(keys);
    assert.deepEqual(chosen(), [["taylor2026"], -1], keys);
    assert.equal(search.ownerDocument.activeElement, search);
  }
  // So does Escape.
  opened.openChip = 0;
  search.ownerDocument.activeElement = page;
  opened.onEscapeKey({ key: "Escape" });
  assert.deepEqual(chosen(), [["taylor2026"], -1]);
  // A reference already chosen is neither added again nor removed.
  press("Shift+Enter");
  press("Alt+Enter");
  assert.deepEqual(chosen(), [["taylor2026"], 0]);
  // Enter in the page field cites, once.
  let cited = 0;
  opened.choose = () => cited++;
  search.ownerDocument.activeElement = page;
  opened.selectSuggestion(null, { key: "Enter" });
  opened.selectSuggestion(null, { key: "Enter", repeat: true });
  assert.equal(cited, 1);
});

test("Cmd+Enter opens the paper at its page, from the library it is in", async () => {
  const { opened, plugin } = await modal({ file: references });
  const asked = [];
  resolveCommand = (file, args) => {
    asked.push(args);
    return [process.execPath, ["-e", "require('node:fs').writeSync(1, 'ibis 0')"]];
  };
  plugin.fileOf = { shared: "/invented/library.bib" };
  const item = { id: { library: "shared" }, key: "vale2024", locator: { term: "page", value: "12" } };
  opened.chooser = { values: [item], selectedItem: 0 };
  try {
    opened.keys.get("Mod+Enter")({ key: "Enter", preventDefault() {} });
    for (let tries = 0; tries < 2000 && !asked.some((args) => args[0] === "preview"); tries++) await new Promise((done) => setTimeout(done, 5));
  } finally {
    resolveCommand = direct;
  }
  assert.deepEqual(asked.at(-1), ["preview", "vale2024", "--page", "12", "--file", "/invented/library.bib"]);
  assert.deepEqual(opened.picks, []);
});

test("the key under the pointer is the one written after @", () => {
  const { keyAt } = IbisPlugin;
  const line = "As [@taylor2026, p. 3] and @dale2025. Mail a@b.com or @Ünal-2020:x.";
  assert.equal(keyAt(line, line.indexOf("taylor")).key, "taylor2026");
  assert.equal(keyAt(line, line.indexOf("@dale")).key, "dale2025");
  assert.equal(keyAt(line, line.indexOf("b.com")), null);
  assert.equal(keyAt(line, line.indexOf("Ünal")).key, "Ünal-2020:x");
  assert.equal(keyAt(line, 0), null);
  // As Ibis writes a key that would end early.
  const braced = "As [see @{o'brien2020}, p. 3].";
  assert.deepEqual(keyAt(braced, braced.indexOf("brien")), { key: "o'brien2020", from: 8, to: 22 });
  assert.deepEqual(IbisPlugin.keysIn(braced), ["o'brien2020"]);
});

test("a note's references are listed once each, with the lines citing them", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const text = "# Draft\n\nAs [@taylor2026, p. 3] and @missing2020.\n\nAgain @taylor2026.\n";
  const { rows, complete } = await IbisPlugin.cited(plugin, text);
  assert.ok(complete);
  assert.deepEqual(rows.map((row) => [row.key, row.status, row.lines]), [
    ["taylor2026", "found", [3, 5]],
    ["missing2020", "not-found", [3]],
  ]);
  assert.equal(rows[0].record.csl.title, "Synthetic signals");
  assert.equal(rows[1].record, null);
});

test("a note's reference list comes in the chosen style, as Markdown too", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const text = "As [@taylor2026, p. 3] and @dale2025 and @missing2020.";
  const { entries } = await IbisPlugin.cited(plugin, text);
  // APA orders by author: Dale before Taylor; the missing key has no entry.
  assert.deepEqual(entries.map((entry) => entry.row.key), ["dale2025", "taylor2026"]);
  assert.equal(IbisPlugin.markdown(entries[0].runs), "Dale, M. (2025). *Invented data*. Imaginary Press.");
  plugin.settings.style = "chicago-notes-bibliography";
  const chicago = await IbisPlugin.cited(plugin, text);
  assert.match(IbisPlugin.markdown(chicago.entries[0].runs), /^Dale, Morgan\. \*Invented Data\*\./);
});

test("a note's citations read in the chosen style, as the whole note numbers them", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const text = "灯 🏮👩‍🔬 As [see @taylor2026, p. 3] and @dale2025 says.\n\n[@missing2020]; [@dale2025].";
  const read = async (style) => {
    plugin.settings.style = style;
    const found = await IbisPlugin.written(plugin, text);
    return { found, shown: found.citations.map((one) => one.runs && one.runs.map((run) => run.text).join("")) };
  };
  const apa = await read("apa");
  assert.deepEqual(apa.found.citations.map((one) => one.source), ["[see @taylor2026, p. 3]", "@dale2025", "[@missing2020]", "[@dale2025]"]);
  assert.deepEqual(apa.shown, ["(see Taylor & Dale, 2026, p. 3)", "Dale (2025)", null, "(Dale, 2025)"]);
  assert.equal(apa.found.entries.length, 2);
  // A numeric style numbers by the note's order, the same in its list.
  const ieee = await read("ieee");
  assert.deepEqual([ieee.shown[0], ieee.shown[3]], ["see [1, p. 3]", "[2]"]);
  assert.deepEqual(ieee.found.entries.map((entry) => entry.key), ["taylor2026", "dale2025"]);
  // A note style makes each citation the next note, the author in the sentence too.
  const notes = await read("chicago-notes-bibliography");
  assert.ok(notes.found.notes);
  assert.deepEqual(notes.found.citations.map((one) => one.note), [1, 2, 0, 3]);
});

test("a note copies as a finished document: citations in its style, notes as footnotes, the list in place", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const finished = (text) => plugin.api.v1.finished(text);
  const note = "---\ncsl: apa\n---\n🏮 As [see @taylor2026, p. 3] and @dale2025 says; [@missing2020].\n\n```ibis-bibliography\n```\n\nThe end.";
  assert.equal(
    await finished(note),
    "🏮 As (see Taylor & Dale, 2026, p. 3) and Dale (2025) says; [@missing2020].\n\n" +
      "Dale, M. (2025). *Invented data*. Imaginary Press.\n\n" +
      "Taylor, A., & Dale, M. (2026). *Synthetic signals*. Imaginary Press.\n\nThe end.\n",
  );
  // A note style's citations become footnotes against the word before; with no live list, the list ends the note.
  const notes = await finished("---\ncsl: chicago-notes-bibliography\n---\nAs shown [@dale2025].");
  assert.match(notes, /^As shown\[\^1\]\.\n\n## References\n\nDale, Morgan\. .+\n\n\[\^1\]: Morgan Dale, .+\n$/s);
});

test("on a phone, citations show as a computer last read them, found again after edits", { skip: !process.env.IBIS && "IBIS is not set" }, async (t) => {
  const { plugin } = await modal({ file: references });
  const on = {};
  plugin.app.vault.on = (name, act) => { on[name] = act; };
  await plugin.onload();
  const list = IbisPlugin.blockOptions("from: [[Chapter 1]]\nstyle: ieee");
  await IbisPlugin.written(plugin, "# A\n\nAs [@dale2025] says; [@missing2020].", "Draft.md");
  await IbisPlugin.written(plugin, "The chapter [@taylor2026].", "Draft.md", false, list);
  // A copy of a note already read, a blank note, and the note's new name.
  await IbisPlugin.written(plugin, "# A\n\nAs [@dale2025] says; [@missing2020].", "Copy.md");
  assert.deepEqual((await IbisPlugin.written(plugin, "\n", "Blank.md")).citations, []);
  await new Promise((resolve) => setTimeout(resolve, 0));
  on.rename({ path: "A.md" }, "Draft.md");
  assert.deepEqual(Object.keys(plugin.shown).map((name) => name.split("\n")[0]).sort(), ["A.md", "A.md", "Copy.md"]);
  // The plugin loads again as Obsidian's phone app loads it, from data.json alone.
  const main = createRequire(import.meta.url).resolve("./main.js");
  const desktop = Module._cache[main];
  delete Module._cache[main];
  phone = true;
  obsidian.Platform = { isDesktopApp: false };
  t.after(() => { phone = false; delete obsidian.Platform; Module._cache[main] = desktop; });
  const Phone = createRequire(import.meta.url)("./main.js");
  const reader = new Phone();
  reader.data = JSON.parse(JSON.stringify({ shown: plugin.shown }));
  await reader.onload();
  assert.equal(reader.engine, undefined);
  const read = await Phone.written(reader, "# A\n\n🏮 A line written on the phone.\n\nAs [@dale2025] says; [@missing2020] and [@new2027].", "A.md");
  assert.deepEqual(
    read.citations.map((one) => [one.source, one.cited.place.line, one.cited.place.column, one.runs && one.runs.map((run) => run.text).join("")]),
    [["[@dale2025]", 5, 4, "(Dale, 2025)"], ["[@missing2020]", 5, 22, null]],
  );
  assert.equal(read.entries.length, 1);
  const listed = await Phone.written(reader, "The chapter [@taylor2026].", "A.md", false, list);
  assert.deepEqual(listed.entries.map(({ key, margin }) => [key, margin.map(({ text }) => text).join("")]), [["taylor2026", "[1]"]]);
  assert.deepEqual((await Phone.written(reader, "Unread [@dale2025].", "B.md")).citations, []);
});

test("a note's csl and lang properties choose its style, as Pandoc reads them", () => {
  const plugin = new IbisPlugin();
  plugin.settings = { style: "apa" };
  const front = { "a.md": { csl: "styles/ieee.csl", lang: "de-DE" }, "b.md": { lang: "not a language" }, "c.md": null };
  plugin.app.vault.getAbstractFileByPath = (path) => ({ path });
  plugin.app.metadataCache.getFileCache = (file) => ({ frontmatter: front[file.path] });
  assert.deepEqual(IbisPlugin.noteStyle(plugin, "a.md"), { style: "ieee", locale: "de-DE" });
  assert.deepEqual(IbisPlugin.noteStyle(plugin, "b.md"), { style: "apa", locale: null });
  assert.deepEqual(IbisPlugin.noteStyle(plugin, "c.md"), { style: "apa", locale: null });
  assert.deepEqual(IbisPlugin.noteStyle(plugin, undefined), { style: "apa", locale: null });
  // Text just typed wins over Obsidian's cache, which catches up later.
  assert.deepEqual(IbisPlugin.noteStyle(plugin, "a.md", "---\ncsl: 'nature.csl'\ntags: [x]\n---\nSee [@a]."), { style: "nature", locale: null });
  assert.deepEqual(IbisPlugin.noteStyle(plugin, "a.md", "No properties [@a]."), { style: "ieee", locale: "de-DE" });
});

test("Markdown keeps a reference's own asterisks and brackets as text", () => {
  const runs = [{ text: "Vale, A. (2026). " }, { text: "On *stars* [and] _wind_ ", italic: true }, { text: "Press." }];
  assert.equal(IbisPlugin.markdown(runs), "Vale, A. (2026). *On \\*stars\\* \\[and\\] \\_wind\\_* Press.");
  // Nature raises its citation numbers; H2O lowers its 2.
  assert.equal(IbisPlugin.markdown([{ text: "Waves" }, { text: "3", script: "superscript" }]), "Waves<sup>3</sup>");
  assert.equal(IbisPlugin.markdown([{ text: "H" }, { text: "2", script: "subscript" }, { text: "O" }]), "H<sub>2</sub>O");
});

test("a reference note's front matter is typed for Bases; its text keeps the library's", () => {
  const { fill, fields, noteName } = IbisPlugin;
  const csl = { title: "Tides: a \"study\"", author: [{ given: "Mira", family: "Vale" }, { given: "Jan", "non-dropping-particle": "van den", family: "Berg" }, { literal: "Harbour Board" }], issued: { "date-parts": [[2026]] }, DOI: "10.5555/x", "container-title": "Coastal Notes", type: "article-journal" };
  const values = fields("vale:2026/x", csl);
  const note = fill("---\ntitle: {{title}}\nauthors: {{authors}}\nyear: {{year}}\nvenue: {{venue}}\nurl: {{url}}\nadded: {{date}}\nkept: {{unknown}}\n---\n# {{title}}\n{{authors}} · {{year}} · {{doi}}\n", values);
  const today = new Date().toISOString().slice(0, 10);
  assert.equal(note, `---\ntitle: "Tides: a \\"study\\""\nauthors: ["Mira Vale","Jan van den Berg","Harbour Board"]\nyear: 2026\nvenue: "Coastal Notes"\nurl: \nadded: ${today}\nkept: {{unknown}}\n---\n# Tides: a "study"\nMira Vale, Jan van den Berg, Harbour Board · 2026 · 10.5555/x\n`);
  assert.equal(fill("No front matter: {{citekey}}", values), "No front matter: vale:2026/x");
  assert.equal(fields("x", { issued: { "date-parts": [["2031"]] } }).year, 2031);
  assert.equal(noteName("vale:2026/x#1"), "vale-2026-x-1");
});

test("the references base lists the notes folder's reference notes, newest first", () => {
  const base = IbisPlugin.referencesBase("Reading/References");
  assert.match(base, /^filters:\n  and:\n    - "file.inFolder\(\\"Reading\/References\\"\)"\n    - "file.ext == \\"md\\""\n    - "citekey"\n/);
  assert.match(base, /views:\n  - type: table\n    name: "All references"\n    order:\n      - file.name\n      - note.title\n      - note.authors\n      - note.year\n/);
  assert.match(base, /name: "By type"\n    groupBy:\n      property: note.type\n/);
  assert.doesNotMatch(IbisPlugin.referencesBase("/"), /inFolder/);
});

test("the panel follows the note beside it, reads it once its words are there, and lets go when it closes", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const plugin = new IbisPlugin();
  plugins.push(plugin);
  const ready = [], on = {}, note = new obsidian.MarkdownView(), counted = [];
  let words = "", open = [{ view: note }];
  note.editor = { getValue: () => words };
  Object.assign(plugin.app.workspace, {
    on: (name, act) => { on[name] = act; }, onLayoutReady: (act) => ready.push(act),
    getMostRecentLeaf: () => open[0], getLeavesOfType: (type) => type === "markdown" ? open : [],
  });
  await plugin.onload();
  plugin.count = () => counted.push(plugin.note?.editor.getValue());
  const settle = () => t.mock.timers.tick(1);
  // Obsidian opened with the panel in front, and the note's words are not read yet.
  for (const act of ready) act();
  settle();
  words = "As [@dale2025].";
  on["active-leaf-change"]();
  settle();
  on["layout-change"]();
  settle();
  open = [];
  on["layout-change"]();
  settle();
  assert.deepEqual(counted, ["", words, undefined]);
});

test("the panel lists every reference of a long note, as the status bar counts them", needsIbis, async (t) => {
  const folder = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const keys = Array.from({ length: 150 }, (_, index) => `work${index + 1}`);
  const file = join(folder, "long.bib");
  await writeFile(file, keys.map((key, index) => `@book{${key}, title={Invented work ${index + 1}}, author={Vale, Ada}, year={2020}}`).join("\n"));
  const { plugin } = await modal({ file });
  const words = "Invented words between the citations. ".repeat(15);
  const text = `---\naliases: ["@alias2020"]\n---\n${keys.map((key) => `${words}[@${key}]`).join("\n\n")}\n\n@gone2020`;
  assert.ok(Buffer.byteLength(text) > 80 * 1024);
  const { rows, entries, complete } = await IbisPlugin.cited(plugin, text);
  assert.deepEqual([rows.length, rows.at(-1).key, rows.at(-1).status, entries.length, complete], [151, "gone2020", "not-found", 150, true]);
  plugin.note = { editor: { getValue: () => text } };
  await plugin.count();
  assert.equal(plugin.statusEl.text, "150 cited · 1 missing");
  // While the last key is still being written it is not missing yet; once the cursor leaves it, it is.
  let ch = 9;
  const lines = text.split("\n");
  Object.assign(plugin.note.editor, { hasFocus: () => true, getCursor: () => ({ line: lines.length - 1, ch }), getLine: (line) => lines[line] });
  await plugin.count();
  assert.equal(plugin.statusEl.text, "150 cited");
  ch = 0;
  await plugin.count();
  assert.equal(plugin.statusEl.text, "150 cited · 1 missing");
  // More than Ibis reads at once is refused before it is sent, and Ibis goes on.
  const running = plugin.engine.child;
  await assert.rejects(IbisPlugin.cited(plugin, "x".repeat(2 * 1024 * 1024)), /longer than Ibis reads at once/);
  assert.equal((await IbisPlugin.cited(plugin, "As [@work1].")).rows[0].key, "work1");
  assert.equal(plugin.engine.child, running);
});

test("a key two references have says so, never that it is missing or written out", needsIbis, async (t) => {
  const folder = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const copy = join(folder, "project.bib");
  await copyFile(references, copy);
  const { plugin } = await modal({ file: `${references}\n${copy}` });
  const { rows } = await IbisPlugin.cited(plugin, "See [@dale2025, p. 3].");
  assert.deepEqual(rows.map(({ key, status, record }) => [key, status, record]), [["dale2025", "ambiguous", null]]);
});

test("a vault follows the style, language and history chosen in Ibis, and a style of its own wins", needsIbis, async (t) => {
  const folder = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  const before = process.env.IBIS_CONFIG_DIR;
  await writeFile(join(folder, ".ibis-test-profile"), "", { flag: "wx" });
  process.env.IBIS_CONFIG_DIR = folder;
  t.after(async () => {
    if (before === undefined) delete process.env.IBIS_CONFIG_DIR;
    else process.env.IBIS_CONFIG_DIR = before;
    await rm(folder, { recursive: true, force: true });
  });
  const profile = join(folder, process.platform === "darwin" ? "com.ibiscite.ibis.native" : "com.ibiscite.ibis.nightly");
  await mkdir(profile);
  const choose = (choices) => writeFile(join(profile, "settings.json"), JSON.stringify({ schema_version: 2, ...choices }));
  await choose({ output: "ieee" });
  const { plugin } = await modal({ file: references });
  const shown = async (text = "As [@dale2025].") => (await IbisPlugin.written(plugin, text)).citations[0].runs.map((run) => run.text).join("");
  assert.equal(await shown(), "[1]");
  await IbisPlugin.remember(plugin, [{ key: "dale2025" }]);
  assert.ok(plugin.app.local["ibis-picks"].dale2025);
  // Chosen in Ibis while Obsidian is open, and seen on coming back.
  await choose({ output: "apa", citation_locale: "de-DE", recent_citations: false });
  await plugin.followIbis();
  assert.equal(await shown("As [@dale2025, p. 4]."), "(Dale, 2025, S. 4)");
  await IbisPlugin.remember(plugin, [{ key: "taylor2026" }]);
  assert.deepEqual([plugin.picks, plugin.app.local["ibis-picks"]], [{}, null]);
  plugin.settings.style = "ieee";
  assert.equal(await shown(), "[1]");
  assert.deepEqual([plugin.choices.libraries, plugin.choices.adds_to], [["references"], "references"]);
});

test("a search keeps its page and signal when the running Ibis cannot answer", needsIbis, async () => {
  const { opened, plugin, editor } = await modal({ file: references });
  plugin.engine.call = async () => {
    throw new Error("stopped");
  };
  const [found] = await opened.getSuggestions("see synthetic signals p 12");
  assert.deepEqual([found.key, found.prefix, found.typed], ["taylor2026", "see", "p 12"]);
  await opened.onChooseSuggestion(found);
  assert.equal(editor.value, "See [see @taylor2026, p. 12].");
});

test("a note's counts take the language's plural forms", () => {
  const { citedSummary } = IbisPlugin;
  assert.equal(citedSummary(1, 0), "1 cited");
  assert.equal(citedSummary(3, 2), "3 cited · 2 missing");
});

test("cited references rank by how often and how lately they were cited", () => {
  const { ranked } = IbisPlugin;
  const now = Date.UTC(2026, 11, 8);
  const hour = 3_600_000;
  const picks = {
    // Ten citations a month ago weigh 5; three this week weigh 6; one just now weighs 8.
    old: { count: 10, last: now - 700 * hour },
    week: { count: 3, last: now - 30 * hour },
    now: { count: 1, last: now - 1000 },
    // Two citations today also weigh 8; a tie goes to the later one.
    today: { count: 2, last: now - 2 * hour },
    earlier: { count: 2, last: now - 3 * hour },
  };
  assert.deepEqual(ranked(picks, now), ["now", "today", "earlier", "week", "old"]);
});

test("settings keep known keys from data.json and the command on this computer", async () => {
  const plugin = new IbisPlugin();
  plugin.data = { file: "a.bib", command: "/elsewhere/ibis", recent: ["x"], trigger: "#", render: "yes" };
  plugin.app.local["ibis-command"] = "/here/ibis";
  await plugin.loadSettings();
  assert.equal(plugin.settings.command, "/here/ibis");
  assert.equal(plugin.settings.file, "a.bib");
  assert.equal(plugin.settings.trigger, "@");
  assert.equal(plugin.settings.render, true);
  plugin.settings.command = "/new/ibis";
  await plugin.saveSettings();
  assert.equal(plugin.app.local["ibis-command"], "/new/ibis");
  assert.equal("command" in plugin.saved || "recent" in plugin.saved, false);
});

test("a setting changed after a sync is saved, and half a path is not looked for", async () => {
  const plugin = new IbisPlugin();
  plugin.data = { file: "a.bib" };
  await plugin.onload();
  plugins.push(plugin);
  let stops = 0;
  plugin.engine.stop = () => { stops++; };
  const change = {};
  const control = (name) => {
    const it = { setPlaceholder: () => it, setValue: () => it, onChange: (act) => { change[name] = act; return it; } };
    return it;
  };
  const rows = plugin.settingsTab.groups().flatMap(({ items }) => items);
  const files = rows.find(({ aliases }) => aliases?.includes("RIS"));
  files.render({ addTextArea: (setup) => setup(control("file")) });
  rows.find(({ name }) => name === "Zotero").render({ addToggle: (setup) => setup(control("zotero")) });

  plugin.data = { file: "a.bib", trigger: "[@" };
  await plugin.onExternalSettingsChange();
  stops = 0;
  await change.file("b.b");
  await change.file("b.bib");
  assert.deepEqual([plugin.saved.file, plugin.saved.trigger, stops], ["b.bib", "[@", 0]);
  await change.zotero(true);
  assert.deepEqual([plugin.saved.zotero, stops], [true, 1]);
});

test("stopped and started again at once, only one ibis runs", async () => {
  const { plugin } = await modal({});
  const { engine } = plugin;
  const starts = [];
  engine.spawn = () => new Promise((resolve) => starts.push(resolve));
  engine.stop();
  const first = engine.start();
  engine.stop();
  const second = engine.start();
  starts[0]();
  await first;
  assert.equal(engine.start(), second);
  assert.equal(starts.length, 2);
  starts[1]();
  await second;
});

test("the @ trigger can be [@ or @@ when another plugin answers @", async () => {
  const { plugin } = await modal({});
  const [suggest] = plugin.suggests;
  const line = (text) => ({ getLine: () => text });
  plugin.settings.trigger = "[@";
  assert.equal(suggest.onTrigger({ line: 0, ch: 6 }, line("On @tom")), null);
  assert.equal(suggest.onTrigger({ line: 0, ch: 9 }, line("[x] @tom")), null);
  assert.equal(suggest.onTrigger({ line: 0, ch: 18 }, line("See [@a, p. 2; @ta")).query, "ta");
  plugin.settings.trigger = "@@";
  assert.equal(suggest.onTrigger({ line: 0, ch: 7 }, line("On @tom")), null);
  const context = suggest.onTrigger({ line: 0, ch: 8 }, line("On @@tay"));
  assert.deepEqual([context.start.ch, context.query], [3, "tay"]);
});

test("a reference list block reads its options and the notes it lists", async () => {
  const { blockOptions, blockText } = IbisPlugin;
  assert.deepEqual(blockOptions("style: styles/ieee.csl\nlang: de-DE\nfrom: [[Chapter 1]], [[Chapter 2#Methods|two]]\nfrom: [[Gone]]\nnoise"), {
    style: "ieee",
    locale: "de-DE",
    from: ["Chapter 1", "Chapter 2", "Gone"],
  });
  assert.deepEqual(blockOptions(""), { style: "", locale: null, from: [] });
  const plugin = new IbisPlugin();
  const notes = { "Book/Chapter 1.md": "One [@a].", "Book/Chapter 2.md": "Two [@b].", "Book/Index.md": "Here [@c]." };
  const { TFile } = obsidian;
  const file = (path) => Object.assign(new TFile(), { path });
  plugin.app.vault.getAbstractFileByPath = (path) => (notes[path] ? file(path) : null);
  plugin.app.vault.cachedRead = async (one) => notes[one.path];
  plugin.app.metadataCache.getFirstLinkpathDest = (link) => (notes[`Book/${link}.md`] ? file(`Book/${link}.md`) : null);
  const listed = await blockText(plugin, blockOptions("from: [[Chapter 1]], [[Chapter 2]], [[Gone]]"), "Book/Index.md");
  assert.deepEqual(listed, { paths: ["Book/Chapter 1.md", "Book/Chapter 2.md"], missing: ["Gone"], text: "One [@a].\n\nTwo [@b]." });
  const own = await blockText(plugin, blockOptions(""), "Book/Index.md");
  assert.deepEqual(own, { paths: ["Book/Index.md"], missing: [], text: "Here [@c]." });
});

test("other plugins search, cite and list through api.v1", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const ibis = plugin.api.v1;
  const [found] = await ibis.search("synthetic");
  assert.equal(found.key, "taylor2026");
  assert.equal(await ibis.cite([found]), "[@taylor2026]");
  assert.equal(await ibis.cite(["@taylor2026", "dale2025"]), "[@taylor2026; @dale2025]");
  assert.equal(await ibis.cite({ ...found, locator: { term: "page", value: "4" } }), "[@taylor2026, p. 4]");
  await assert.rejects(ibis.cite(["gone2020"]), /@gone2020\u2069 isn’t in your libraries/);
  await assert.rejects(ibis.references("Nowhere.md"), /no note at \u2068Nowhere.md\u2069/);
  assert.ok(Object.isFrozen(ibis));
});

test("a library file that is gone is left out with one notice; with none left, searching says why", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const gone = join(tmpdir(), "ibis-gone-library.bib");
  notices.length = 0;
  const { opened, plugin } = await modal({ file: `${gone}\n${references}` });
  const [found] = await opened.getSuggestions("synthetic signals");
  assert.equal(found.key, "taylor2026");
  await opened.getSuggestions("synthetic");
  assert.equal(notices.filter((text) => text.includes(gone)).length, 1);
  plugin.settings.file = gone;
  plugin.engine.stop();
  await assert.rejects(plugin.api.v1.search("synthetic"), (error) => error.message.startsWith("No library file was found:") && error.message.includes(gone));
});

test("edit citation is offered only with the cursor in a citation", () => {
  const { onCitation } = IbisPlugin;
  const line = "See [see @vale2024, p. 4] and @fen2023. A [link] and [x] @y.";
  assert.equal(onCitation(line, line.indexOf("p. 4")), true);
  assert.equal(onCitation(line, line.indexOf("[see")), false);
  assert.equal(onCitation(line, line.indexOf("[see") + 1), true);
  assert.equal(onCitation(line, line.indexOf("fen")), true);
  assert.equal(onCitation(line, line.indexOf("and @")), false);
  assert.equal(onCitation(line, line.indexOf("link")), false);
  assert.equal(onCitation(line, line.indexOf("x]")), false);
});

test("only a real key makes the rest of a bracket a citation", () => {
  const { keyAt, keysIn, onCitation } = IbisPlugin;
  for (const prefix of ["mail a@b.test", "literal \\@fake", "literal \\\\\\@{fake}", "mail a@b.test \\[\\@fake\\]"]) {
    const line = `[${prefix}; @dale2025, p. 2]`;
    assert.equal(onCitation(line, 2), true);
    assert.deepEqual(keysIn(line), ["dale2025"]);
    assert.equal(onCitation(`[${prefix}]`, 2), false, prefix);
  }
  assert.equal(onCitation("[see \\\\@dale2025]", 2), true);
  const adjacent = "[\\@fake-@dale2025]";
  assert.equal(keyAt(adjacent, adjacent.indexOf("dale"))?.key, "dale2025");
});

test("a note's properties are not its citations, and hover finds the citation under a rendered one", () => {
  const { withoutProperties, keysIn, citationSpan } = IbisPlugin;
  const note = "---\ndoi: \"10.1/x\"\nauthor: \"@me\"\n---\nSee [@vale2024, p. 4; @fen2023] and @fen2023 or @dale2025.";
  assert.equal(withoutProperties(note), "\n\n\n\nSee [@vale2024, p. 4; @fen2023] and @fen2023 or @dale2025.");
  assert.equal(withoutProperties("No properties [@a]."), "No properties [@a].");
  assert.deepEqual(keysIn(note), ["vale2024", "fen2023", "dale2025"]);
  const line = "See [see @vale2024, p. 4; @fen2023] and [x].";
  const span = { from: 4, to: 35, keys: ["vale2024", "fen2023"] };
  assert.deepEqual(citationSpan(line, 4), span);
  assert.deepEqual(citationSpan(line, 35), span);
  assert.equal(citationSpan(line, 37), null);
  assert.equal(citationSpan(line, line.indexOf("[x]") + 1), null);
});

test("a reference note's Cited in lists the notes citing its key, kept current as notes change", async () => {
  const { TFile } = obsidian;
  const file = (path) => Object.assign(new TFile(), { path, extension: "md" });
  const texts = new Map([
    ["Drafts/Harbours.md", "Lights changed time [see @okafor2031tidal, p. 12]."],
    ["Drafts/Quay.md", "---\ndoi: x@y\n---\nThe quay [@vale2026lanterns]."],
    ["References/okafor2031tidal.md", "---\ncitekey: okafor2031tidal\n---\n# Tidal lanterns"],
  ]);
  const vault = {
    getMarkdownFiles: () => [...texts.keys()].map(file),
    cachedRead: async (one) => texts.get(one.path),
  };
  const citing = new IbisPlugin.Citing({ app: { vault } });
  assert.deepEqual(await citing.notes("okafor2031tidal"), ["Drafts/Harbours.md"]);
  texts.set("Drafts/Quay.md", "Both [@vale2026lanterns; @okafor2031tidal].");
  citing.changed(file("Drafts/Quay.md"));
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual(await citing.notes("okafor2031tidal"), ["Drafts/Harbours.md", "Drafts/Quay.md"]);
  citing.renamed(file("Drafts/Bay.md"), "Drafts/Quay.md");
  citing.deleted(file("Drafts/Harbours.md"));
  assert.deepEqual(await citing.notes("okafor2031tidal"), ["Drafts/Bay.md"]);
  assert.deepEqual(await citing.notes("nobody1999"), []);
});

/** An editor holding `value`, whose transactions apply their changes as one, as CodeMirror does. */
function editorWith(value, selection = { line: 0, ch: 0 }) {
  return {
    value,
    selection,
    transactions: [],
    getValue() { return this.value; },
    getCursor() { return this.selection; },
    transaction({ changes, selection }) {
      this.transactions.push({ value: this.value, selection: this.selection });
      this.apply(changes);
      if (selection) this.selection = selection.from;
    },
    undo() { Object.assign(this, this.transactions.pop()); },
    apply(changes) {
      const lines = this.value.split("\n");
      const offset = ({ line, ch }) => lines.slice(0, line).reduce((sum, one) => sum + one.length + 1, 0) + ch;
      for (const change of [...changes].sort((a, b) => offset(b.from) - offset(a.from))) {
        this.value = this.value.slice(0, offset(change.from)) + change.text + this.value.slice(offset(change.to));
      }
    },
  };
}

test("a key a letter away from a library key is offered, written everywhere the note cites it, with Undo", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const text = "As [@taylr2026, p. 3; @dale2025] and @taylr2026.\nAlso @taylr20266.";
  const found = await IbisPlugin.written(plugin, text, "Draft.md");
  assert.deepEqual(IbisPlugin.suggestedKeys(found.help.taylr2026), ["taylor2026"]);
  assert.deepEqual(IbisPlugin.suggestedKeys(undefined), []);
  const editor = editorWith(text);
  notices.length = 0;
  await IbisPlugin.changeKey(plugin, editor, "taylr2026", "taylor2026");
  // A longer key that starts the same is another key, left alone.
  assert.equal(editor.getValue(), "As [@taylor2026, p. 3; @dale2025] and @taylor2026.\nAlso @taylr20266.");
  const [said] = notices;
  assert.match(said.text, /Changed \u2068@taylr2026\u2069 to \u2068@taylor2026\u2069 in this note\. Undo$/);
  said.buttons[0].click();
  assert.equal(editor.getValue(), text);
  // Undo leaves a note changed since alone.
  await IbisPlugin.changeKey(plugin, editor, "taylr2026", "taylor2026");
  editor.value += " More.";
  notices.at(-1).buttons[0].click();
  assert.match(editor.getValue(), /@taylor2026\.\nAlso @taylr20266\. More\.$/);
});

test("a mark left for later opens the picker on its words, one reference after another", async () => {
  const text = "One [cite: Rivera, marsh maps; Vale lanterns].\n`[cite: code]` \\[cite: kept] [cite: @key]\nTwo [cite: ].";
  const { plugin } = await modal({});
  const editor = editorWith(text, { line: 1, ch: 0 });
  editor.getLine = (line) => editor.getValue().split("\n")[line];
  editor.setCursor = (at) => { editor.selection = at; };
  const marks = IbisPlugin.openMarks(editor);
  assert.deepEqual(marks.map(({ words, from }) => [words, from.line]), [["Rivera, marsh maps; Vale lanterns", 0], ["", 2]]);

  let opened;
  const open = Modal.prototype.open;
  Modal.prototype.open = function () { opened = this; };
  const next = () => plugin.commands.find((c) => c.id === "fill-next-mark").editorCallback(editor);
  next();
  assert.deepEqual(editor.selection, { line: 2, ch: 4 });
  // Past the last one it starts again at the top.
  editor.selection = { line: 2, ch: 9 };
  next();
  Modal.prototype.open = open;
  assert.equal(opened.inputEl.value, "Rivera, marsh maps");
  const work = (key) => ({ key, id: { library: "l", key }, fingerprint: "f", title: key });
  opened.selectSuggestion(work("rivera"));
  assert.equal(opened.inputEl.value, "Vale lanterns");
  assert.deepEqual(opened.picks.map((pick) => pick.key), ["rivera"]);
  await opened.write(async () => "[@rivera; @vale]");
  assert.equal(editor.getValue(), text.replace("[cite: Rivera, marsh maps; Vale lanterns]", "[@rivera; @vale]"));
  editor.undo();
  assert.equal(editor.getValue(), text);

  const empty = editorWith("Nothing to fill.");
  notices.length = 0;
  plugin.commands.find((c) => c.id === "fill-next-mark").editorCallback(empty);
  assert.equal(notices[0], "This note has no [cite: …] marks to fill in.");
});

test("a key is changed only where Ibis reads a citation", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const kept = [
    "---", "citekey: taylr2026", "source: \"@taylr2026\"", "---",
    "```yaml", "author: \"[@taylr2026]\"", "```", "",
    "~~~", "@taylr2026", "~~~", "",
    "Write `@taylr2026` or ``[@taylr2026]``. <!-- @taylr2026 -->", "",
    "Mail pat@taylr2026 or \\@taylr2026.", "",
  ];
  const cites = ["Bridges 🌉 [see `@taylr2026` and @taylr2026, p. 3;", "also @taylr2026] and @{taylr2026}, and -@taylr2026."];
  const editor = editorWith([...kept, ...cites].join("\n"));
  await IbisPlugin.changeKey(plugin, editor, "taylr2026", "taylor2026");
  assert.deepEqual(editor.getValue().split("\n"), [
    ...kept,
    "Bridges 🌉 [see `@taylr2026` and @taylor2026, p. 3;", "also @taylor2026] and @{taylor2026}, and -@taylor2026.",
  ]);
  notices.at(-1).buttons[0].click();
  assert.equal(editor.getValue(), [...kept, ...cites].join("\n"));
});

test("a changed key keeps an escaped one, and gets braces when it needs them", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const before = "See [literal \\@{old2020} or @{old2020}] and @old2020, then @old2020.";
  const editor = editorWith(before);
  await IbisPlugin.changeKey(plugin, editor, "old2020", "o'brien2020");
  assert.equal(editor.getValue(), "See [literal \\@{old2020} or @{o'brien2020}] and @{o'brien2020}, then @{o'brien2020}.");
  notices.at(-1).buttons[0].click();
  assert.equal(editor.getValue(), before);
});

test("a key is not changed in a note edited while Ibis reads it", { skip: !process.env.IBIS && "IBIS is not set" }, async () => {
  const { plugin } = await modal({ file: references });
  const editor = editorWith("See @taylr2026.");
  const change = IbisPlugin.changeKey(plugin, editor, "taylr2026", "taylor2026");
  editor.value = "Now see @taylr2026.";
  await assert.rejects(change);
  assert.equal(editor.getValue(), "Now see @taylr2026.");
});

test("Ibis with no library chosen says what to do, not how it failed", { skip: !process.env.IBIS && "IBIS is not set" }, async (t) => {
  const empty = await mkdtemp(join(tmpdir(), "ibis-no-library-"));
  const before = process.env.IBIS_CONFIG_DIR;
  await writeFile(join(empty, ".ibis-test-profile"), "", { flag: "wx" });
  process.env.IBIS_CONFIG_DIR = empty;
  t.after(async () => {
    if (before === undefined) delete process.env.IBIS_CONFIG_DIR;
    else process.env.IBIS_CONFIG_DIR = before;
    await rm(empty, { recursive: true, force: true });
  });
  const { plugin } = await modal({});
  await assert.rejects(plugin.api.v1.search("anything"), (error) => error.message.startsWith("Ibis: no library is chosen yet."));
  notices.length = 0;
  await plugin.onUserEnable();
  assert.match(notices[0], /^Ibis: no library is chosen yet\./);
  const { plugin: ready } = await modal({ file: references });
  notices.length = 0;
  await ready.onUserEnable();
  assert.deepEqual(notices, ["Ibis is ready. Type @ in a note to cite."]);
});

test("a reference note made before, here or by another plugin, is opened instead of a new one", () => {
  const plugin = new IbisPlugin();
  plugin.settings = { notes: "References" };
  const own = { path: "References/vale2024.md", basename: "vale2024" };
  const property = { path: "Literature/Vale lanterns.md", basename: "Vale lanterns" };
  const named = { path: "Zotero/@oro2023.md", basename: "@oro2023" };
  plugin.app.vault.getAbstractFileByPath = (path) => (path === own.path ? own : null);
  plugin.app.vault.getMarkdownFiles = () => [own, property, named];
  plugin.app.metadataCache.getFileCache = (file) => (file === property ? { frontmatter: { citekey: "vale2025" } } : null);
  plugin.app.metadataCache.getFirstLinkpathDest = (link) => (link === "@oro2023" ? named : null);
  assert.equal(IbisPlugin.existingNote(plugin, "vale2024"), own);
  assert.equal(IbisPlugin.existingNote(plugin, "vale2025"), property);
  assert.equal(IbisPlugin.existingNote(plugin, "oro2023"), named);
  assert.equal(IbisPlugin.existingNote(plugin, "lin2021"), null);
});

for (const [from, named] of [["the Ibis app's library", false], ["the plugin's own .bib", true]]) test(`a looked-up reference goes into ${from}, shown first, with Undo`, { skip: !process.env.IBIS && "IBIS is not set" }, async (t) => {
  const config = await mkdtemp(join(tmpdir(), "ibis-app-library-"));
  const library = join(config, "My References.bib");
  await copyFile(references, library);
  const before = await readFile(library);
  // The Ibis app's choice, as its Welcome saves it after making a new file.
  const profile = join(config, process.platform === "darwin" ? "com.ibiscite.ibis.native" : "com.ibiscite.ibis.nightly");
  await mkdir(profile, { recursive: true });
  await writeFile(join(profile, "settings.json"), JSON.stringify({ schema_version: 2, library: { bibtex: library } }));
  const was = process.env.IBIS_CONFIG_DIR;
  await writeFile(join(config, ".ibis-test-profile"), "", { flag: "wx" });
  process.env.IBIS_CONFIG_DIR = config;
  t.after(async () => {
    if (was === undefined) delete process.env.IBIS_CONFIG_DIR;
    else process.env.IBIS_CONFIG_DIR = was;
    await rm(config, { recursive: true, force: true });
  });
  const { opened, plugin } = await modal(named ? { file: library } : {});
  const found = await opened.getSuggestions("10.5555/nowhere.2026");
  assert.deepEqual(found, [{ lookup: "10.5555/nowhere.2026" }]);
  // Only the lookup is stood in for, so nothing reaches the network; the addition is Ibis's own.
  const call = plugin.engine.call.bind(plugin.engine);
  const record = { DOI: "10.5555/nowhere.2026", title: "Nowhere Harbour", type: "article-journal", author: [{ family: "Lin", given: "Wen" }], issued: { "date-parts": [[2025]] } };
  plugin.engine.call = (method, params, ticket) => (method === "lookup" ? Promise.resolve({ record, citation: "Lin (2025)" }) : call(method, params, ticket));
  const open = Modal.prototype.open;
  let title = null;
  Modal.prototype.open = function () {
    if (this.preview?.contents) {
      title = this.library;
      this.done(true);
    }
  };
  opened.inputEl.dispatchEvent = () => {};
  notices.length = 0;
  await opened.onChooseSuggestion(found[0]);
  Modal.prototype.open = open;
  // The review names the whole place, so two files of one name are told apart.
  const real = await realpath(library);
  const home = homedir() + sep;
  const place = real.startsWith(home) ? `~/${real.slice(home.length).replaceAll(sep, "/")}` : real;
  assert.equal(title, place);
  assert.match(await readFile(library, "utf8"), /@article\{lin2025,/);
  assert.equal(opened.inputEl.value, "lin2025");
  const [added] = notices;
  assert.equal(added.text, `Added \u2068@lin2025\u2069 to \u2068${place}\u2069. Undo`);
  await added.buttons[0].click();
  assert.deepEqual(await readFile(library), before);
  assert.equal(notices.at(-1), "Removed \u2068@lin2025\u2069 again.");
});

/** What each citation of `text` shows as in APA; null for one shown as written. */
async function shownIn(plugin, text) {
  const found = await IbisPlugin.written(plugin, text);
  return found.citations.map((one) => one.runs && one.runs.map((run) => run.text).join(""));
}
/** Opens the citation at `ch` of a one-line note, changes its references, and updates it. */
async function edited(plugin, line, ch, change) {
  const editor = editorWith(line, { line: 0, ch });
  const open = Modal.prototype.open;
  let opened = null;
  Modal.prototype.open = function () { opened = this; };
  await IbisPlugin.editCitation(plugin, editor);
  Modal.prototype.open = open;
  assert.ok(opened, `${line} does not open: ${notices.at(-1)}`);
  change(opened.picks);
  await opened.choose();
  return editor.value;
}

test("words after a page never run into its number, as Pandoc prints them", needsIbis, async () => {
  const { plugin } = await modal({ file: references });
  const shown = {};
  for (const text of ["[@dale2025, pp. 12, 14, and 20]", "[@dale2025, 1045]", "[@dale2025, 3:16]", "[@dale2025, p. 3, 2nd paragraph]", "[@dale2025, p. 12, emphasis added]"]) {
    // Whether the list is one locator (pp.) or a page and words after it (p.) is the reader's choice.
    [shown[text]] = (await shownIn(plugin, text)).map((one) => one.replace("pp. ", "p. "));
  }
  assert.deepEqual(shown, {
    "[@dale2025, pp. 12, 14, and 20]": "(Dale, 2025, p. 12, 14, and 20)",
    "[@dale2025, 1045]": "(Dale, 2025, p. 1045)",
    "[@dale2025, 3:16]": "(Dale, 2025, 3:16)",
    "[@dale2025, p. 3, 2nd paragraph]": "(Dale, 2025, p. 3, 2nd paragraph)",
    "[@dale2025, p. 12, emphasis added]": "(Dale, 2025, p. 12, emphasis added)",
  });
});

test("every place Ibis writes in a note, Ibis reads back", needsIbis, async () => {
  const { plugin } = await modal({ file: references });
  const lost = [];
  for (const [term, value] of [["page", "e123"], ["page", "S12"], ["page", "12f."], ["section", "2.1"], ["chapter", "3 and 4"], ["figure", "S1"], ["page", "12"]]) {
    const [found] = await plugin.api.v1.search("dale2025");
    const text = await plugin.api.v1.cite({ ...found, locator: { term, value }, suffix: "emphasis added" });
    const { citations } = await IbisPlugin.written(plugin, `See ${text}.`);
    const locator = citations[0]?.cited.cites[0].locator;
    if (locator?.term !== term || locator.value !== value) lost.push(`${text}: ${citations.length} citations, ${JSON.stringify(locator)}`);
  }
  assert.deepEqual(lost, []);
});

test("a page range in LaTeX is read back as its pages", needsIbis, async () => {
  const { plugin } = await modal({ file: references });
  const pages = async (text) => {
    const answer = await plugin.engine.call("check", { text, kind: "latex", cited: true });
    return answer.cited[0].cites[0].locator?.value ?? null;
  };
  assert.equal(await pages("\\autocite[12]{dale2025}"), "12");
  assert.equal(await pages("\\autocite[12--14]{dale2025}"), "12-14");
});

test("a page changed leaves the words around it as they were typed", needsIbis, async () => {
  const { plugin } = await modal({ file: references });
  const page9 = ([pick]) => { pick.locator = { term: "page", value: "9" }; };
  assert.equal(await edited(plugin, "As [see *infra* @dale2025, p. 3].", 20, page9), "As [see *infra* @dale2025, p. 9].");
});

test("words in square brackets after a citation stay part of it", needsIbis, async () => {
  const { plugin } = await modal({ file: references });
  const [found] = await plugin.api.v1.search("dale2025");
  const text = await plugin.api.v1.cite({ ...found, locator: { term: "page", value: "3" }, suffix: "emphasis [mine]" });
  assert.equal(await edited(plugin, `As ${text}.`, 8, ([pick]) => { pick.locator = { term: "page", value: "9" }; }), `As ${text.replace("p. 3", "p. 9")}.`);
});

test("a copied note keeps its footnotes, and the citations in them", needsIbis, async () => {
  const { plugin } = await modal({ file: references });
  const copied = async (csl, text) => (await plugin.api.v1.finished(`---\ncsl: ${csl}\n---\n${text}`)).split("\n\n## References")[0];
  // The brackets of `^[...]` are the footnote's, not the citation's alone.
  assert.match(await copied("apa", "A claim.^[See @dale2025, p. 3]"), /^A claim\.\^\[.*Dale.*\]\s*$/);
});

test("a citation in the note's own footnote is copied there, not as a footnote in a footnote", needsIbis, async () => {
  const { plugin } = await modal({ file: references });
  const done = await plugin.api.v1.finished("---\ncsl: chicago-notes-bibliography\n---\nA claim.[^1]\n\n[^1]: See [@dale2025, p. 3] for details.");
  assert.match(done, /^\[\^1\]: See .*Dale.* for details\.$/m);
});

test("a key two libraries hold is never called missing", needsIbis, async (t) => {
  const folder = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const copy = join(folder, "project.bib");
  await copyFile(references, copy);
  const { plugin } = await modal({ file: `${references}\n${copy}` });
  const { citations } = await IbisPlugin.written(plugin, "See [@dale2025, p. 3].");
  notices.length = 0;
  await IbisPlugin.editCitation(plugin, editorWith("See [@dale2025, p. 3].", { line: 0, ch: 8 }));
  // Editing may refuse, in words a person can act on.
  assert.deepEqual([citations[0].missing, notices.includes("Invalid parameters")], [[], false]);
});

test("Enter after @ writes a key as the picker does", needsIbis, async (t) => {
  const folder = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const file = join(folder, "keys.bib");
  await writeFile(file, "@book{o'brien2020, title = {Invented harbours}, author = {O'Brien, Dee}, year = {2020}}\n");
  const { plugin } = await modal({ file });
  assert.equal(await plugin.api.v1.cite("o'brien2020"), "[@{o'brien2020}]");
  const [suggest] = plugin.suggests;
  let value = "As @harb";
  const editor = { getLine: () => value, setCursor() {}, replaceRange(text, from, to) { value = value.slice(0, from.ch) + text + value.slice(to.ch); } };
  suggest.context = { ...suggest.onTrigger({ line: 0, ch: 8 }, editor), editor };
  suggest.selectSuggestion((await suggest.getSuggestions(suggest.context))[0]);
  const { citations } = await IbisPlugin.written(plugin, `${value} says.`);
  assert.deepEqual([value, citations[0].cited.cites[0].key], ["As @{o'brien2020}", "o'brien2020"]);
});

test("a copied note lists the chapters its live list names", needsIbis, async () => {
  const { plugin } = await modal({ file: references });
  const notes = { "Book.md": "# Sources\n\n```ibis-bibliography\nfrom: [[Chapter 1]]\n```\n", "Chapter 1.md": "See [@dale2025]." };
  const files = Object.fromEntries(Object.keys(notes).map((path) => [path, Object.assign(new obsidian.TFile(), { path })]));
  plugin.app.vault.getAbstractFileByPath = (path) => files[path] || null;
  plugin.app.vault.cachedRead = async (file) => notes[file.path];
  plugin.app.metadataCache.getFirstLinkpathDest = (link) => files[`${link}.md`] || null;
  // The list as the note shows it, from the same two notes.
  const { text } = await IbisPlugin.blockText(plugin, IbisPlugin.blockOptions("from: [[Chapter 1]]"), "Book.md");
  assert.equal((await IbisPlugin.written(plugin, text)).entries.length, 1);
  assert.match(await plugin.api.v1.finished(notes["Book.md"], "Book.md"), /Dale, M\. \(2025\)/);
});

test("a page the chosen format cannot hold is not dropped without a word", needsIbis, async (t) => {
  const config = await mkdtemp(join(tmpdir(), "ibis-obsidian-"));
  const before = process.env.IBIS_CONFIG_DIR;
  await writeFile(join(config, ".ibis-test-profile"), "", { flag: "wx" });
  process.env.IBIS_CONFIG_DIR = config;
  t.after(async () => {
    if (before === undefined) delete process.env.IBIS_CONFIG_DIR;
    else process.env.IBIS_CONFIG_DIR = before;
    await rm(config, { recursive: true, force: true });
  });
  const profile = join(config, process.platform === "darwin" ? "com.ibiscite.ibis.native" : "com.ibiscite.ibis.nightly");
  await mkdir(profile);
  await writeFile(join(profile, "settings.json"), JSON.stringify({
    schema_version: 2,
    app_outputs: [["macos", "md.obsidian"], ["windows", "obsidian.exe"], ["linux", "obsidian"]].map(([system, id]) => ({ app: { system, id }, output: "wiki-link" })),
  }));
  const { plugin } = await modal({ file: references });
  notices.length = 0;
  const line = await edited(plugin, "As [@dale2025, p. 3].", 8, ([pick]) => { pick.locator = { term: "page", value: "9" }; });
  assert.ok(line.includes("9") || notices.length, `${line} lost its page, and nothing said so`);
});

test("a copied note names the style it is really in", needsIbis, async () => {
  const { plugin } = await modal({ file: references });
  const style = async (csl) => (await plugin.api.v1.finished(`---\ncsl: ${csl}\n---\nAs [@dale2025].`)).split("\n")[0];
  assert.equal(await style("my-journal.csl"), "As (Dale, 2025).", "a style Ibis lacks is written in the chosen one, APA");
  const said = [];
  const clipboard = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async (text) => said.push(text) } });
  notices.length = 0;
  try {
    const command = plugin.commands.find((one) => one.id === "copy-note-formatted");
    await command.editorCallback(null, { file: { path: "Draft.md" }, editor: editorWith("---\ncsl: my-journal.csl\n---\nAs [@dale2025].") });
  } finally {
    if (clipboard) Object.defineProperty(navigator, "clipboard", clipboard);
    else delete navigator.clipboard;
  }
  assert.match(said[0], /^As \(Dale, 2025\)\./);
  assert.doesNotMatch(notices[0], /my-journal/);
});

test("a link to a note named @key is a link, with or without other words", needsIbis, async () => {
  const { plugin } = await modal({ file: references });
  const text = "See [[@dale2025]] and [[@dale2025|Dale]].";
  const { citations } = await IbisPlugin.written(plugin, text);
  assert.deepEqual(citations.flatMap((one) => one.missing), []);
  assert.doesNotMatch(await plugin.api.v1.finished(text), /\[\(Dale, 2025\)\]/);
});

test("finishing rereads a corrected library", async () => {
  const { plugin } = await modal({});
  plugin.choices = { style: "apa" };
  let title = "Before";
  plugin.engine.call = async () => ({ outcome: "checked", complete: true, written: { citations: [], entries: [{ content: [{ text: title }] }] } });
  const finish = () => plugin.api.v1.finished("[@vale]");
  assert.match(await finish(), /Before/);
  title = "After";
  assert.match(await finish(), /After/);
});

test("copy offers to visit unformatted citations", async (t) => {
  const { plugin, editor } = await modal({});
  plugin.choices = { style: "apa" };
  editor.getValue = () => "See [@lost]";
  plugin.engine.call = async () => ({ outcome: "checked", cited: [{ cites: [{ key: "lost" }], place: { line: 1, column: 5 }, end: { line: 1, column: 12 } }], written: { citations: [null] } });
  let dialog;
  t.mock.method(Modal.prototype, "open", function () { dialog = this; });
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText() { assert.fail("copied without warning"); } } });
  t.after(() => delete navigator.clipboard);
  const view = { editor };
  await plugin.commands.find(c => c.id === "copy-note-formatted").editorCallback(editor, view);
  const [one] = dialog.getSuggestions("");
  assert.equal(one.source, "[@lost]");
  editor.getLine = editor.getValue;
  editor.setCursor = pos => { editor.selection = pos; };
  editor.scrollIntoView = () => {};
  plugin.app.workspace.setActiveLeaf = () => {};
  dialog.onChooseSuggestion(one);
  assert.deepEqual(editor.selection, { line: 0, ch: 4 });
});

test("opening a shared key asks and uses the selected id and locator", needsIbis, async t => {
  const dir = await mkdtemp(join(tmpdir(), "ibis-shared-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const files = ["Lamps", "Charts"].map(title => join(dir, title + ".bib"));
  for (const [index, file] of files.entries()) await writeFile(file, `@book{vale,title={${index ? "Charts" : "Lamps"}},year={2020}}`);
  const { plugin } = await modal({ file: files.join("\n") });
  const editor = editorWith("[@vale, p. 23]", { line: 0, ch: 3 });
  const call = plugin.engine.call.bind(plugin.engine);
  await plugin.engine.start();
  const links = [];
  plugin.engine.call = async (method, params) => {
    if (method === "libraries") return { libraries: Object.keys(plugin.fileOf).map(id => ({ id, kind: "zotero" })) };
    if (method === "zotero-link") {
      links.push(params);
      return { uri: "zotero://select/library/items/INVENTED" };
    }
    return call(method, params);
  };
  let dialog;
  t.mock.method(Modal.prototype, "open", function () { dialog = this; });
  window.open = () => {};
  t.after(() => delete window.open);
  await plugin.commands.find(c => c.id === "open-reference").editorCallback(editor);
  assert.deepEqual(links, []);
  const options = await dialog.getSuggestions("");
  assert.equal(options.length, 2);
  const charts = options.find(item => item.title === "Charts");
  assert.equal(plugin.fileOf[charts.id.library], files[1]);
  await dialog.onChooseSuggestion(charts);
  assert.deepEqual(links, [{ item: { by: "id", value: charts.id }, target: { kind: "printed", printed: "23" } }]);
});

async function passagePicker(t, command, answers) {
  const { plugin } = await modal({ file: references });
  const editor = editorWith("[@dale2025]", { line: 0, ch: 3 });
  editor.getLine = line => editor.value.split("\n")[line];
  editor.replaceRange = (text, from) => editor.apply([{ from, to: from, text }]);
  const call = plugin.engine.call.bind(plugin.engine);
  plugin.engine.call = async (method, params) => answers[method]?.(params) ?? call(method, params);
  let dialog;
  t.mock.method(Modal.prototype, "open", function () { dialog = this; });
  async function open() {
    dialog = null;
    await plugin.commands.find(c => c.id === command).editorCallback(editor);
    return dialog;
  }
  return { plugin, editor, open };
}

test("PDF words stay literal and only the added citation is active", needsIbis, async t => {
  const passage = { quote: "# [@other] *bold* _word_ `code` [a](b) [[wiki]] <tag> $x$\r\nend", cite_page: "42" };
  const { plugin, editor, open } = await passagePicker(t, "quote-from-pdf", {
    attachments: () => ({ attachments: [{ media_type: "application/pdf", text: "available", id: "invented" }] }),
    quote: () => passage,
  });
  const dialog = await open();
  await dialog.onChooseSuggestion(passage);
  const added = editor.value.slice("[@dale2025] ".length);
  assert.equal(added, "“\\# \\[\\@other\\] \\*bold\\* \\_word\\_ \\`code\\` \\[a\\](b) \\[\\[wiki\\]\\] \\<tag\\> \\$x\\$ end” [@dale2025, p. 42]");
  assert.deepEqual(IbisPlugin.keysIn(added), ["dale2025"]);
  assert.equal(IbisPlugin.onCitation(added, added.indexOf("other")), false);
  assert.deepEqual((await IbisPlugin.cited(plugin, added)).rows.map(row => row.key), ["dale2025"]);
  const mixed = "[mail a@b.test \\[\\@fake\\]; @dale2025, p. 3]";
  editor.value = mixed;
  editor.selection.ch = mixed.indexOf("dale");
  await (await open()).onChooseSuggestion(passage);
  assert.equal(editor.value, mixed + " " + added);
});

test("insert all highlights keeps equal words by source, page and comment exactly once", needsIbis, async t => {
  const mark = { kind: "highlight", text: "- Same words", page: "12", comment: "First" };
  const highlights = [mark, { ...mark, page: "42", comment: "Second" }, { ...mark, page: "42" }, mark];
  const { editor, open } = await passagePicker(t, "insert-highlights", {
    highlights: () => ({ highlights }),
  });
  const other = ["[@taylor2026, p. 12]", "[[@taylor2026]]", "@taylor2026"]
    .map(cite => `“\\- Same words” ${cite}\n\nFirst`).join("\n\n");
  editor.value = "[@dale2025]\n\n" + other;
  async function insertAll() {
    const dialog = await open();
    await dialog.onChooseSuggestion(dialog.getSuggestions("")[0]);
  }
  const first = "“\\- Same words” [@dale2025, p. 12]";
  const second = "“\\- Same words” [@dale2025, p. 42]";
  await insertAll();
  const expected = ["[@dale2025]", first, "First", second, "Second", second, "First", other].join("\n\n");
  assert.equal(editor.value, expected);
  await insertAll();
  assert.equal(editor.value, expected);
  assert.match(notices.pop(), /already in this note/);
  // A new highlight without a comment is distinct from the one with "First".
  highlights.push({ ...mark, comment: null });
  await insertAll();
  assert.equal(editor.value, expected.replace(first, first + "\n\n" + first));
});

test("insert all leaves edited and older quotations alone", needsIbis, async t => {
  const mark = { kind: "highlight", text: "- *Same* [@words]", page: "12", comment: "First" };
  const highlights = [mark];
  const { editor, open } = await passagePicker(t, "insert-highlights", {
    highlights: () => ({ highlights }),
  });
  async function insertAll() {
    const dialog = await open();
    await dialog.onChooseSuggestion(dialog.getSuggestions("")[0]);
  }
  await insertAll();
  const original = editor.value;
  const quote = "“\\- \\*Same\\* \\[\\@words\\]”";
  const line = quote + " [@dale2025, p. 12]";
  assert.equal(original, "[@dale2025]\n\n" + line + "\n\nFirst");
  for (const [name, edited] of Object.entries({
    style: original.replace(line, quote + " (Dale, 2025)"),
    page: original.replace("12", "17"),
    sentence: original.replace(line, "She writes " + quote + " here."),
    list: original.replace(line, "- " + line),
    callout: original.replace(line, "> [!quote]\n> " + line),
    blockquote: original.replace(line, "> " + line),
    removed: original.replace("\n\nFirst", ""),
    comment: original.replace("First", "Revised"),
    unescaped: original.replace(quote, "“" + mark.text + "”"),
    dash: original.replace("\\-", "-"),
    crlf: original.replaceAll("\n", "\r\n"),
  })) {
    await t.test(name, async () => {
      editor.value = edited;
      await insertAll();
      assert.equal(editor.value, edited);
      assert.match(notices.pop(), /already in this note|selects highlights/);
    });
  }
  // An edited quotation might be either page. Still insert unrelated new words.
  editor.value = "[@dale2025]\n\n" + quote;
  highlights.push({ ...mark, page: "42" }, { ...mark, text: "Other" });
  await insertAll();
  assert.equal(editor.value, "[@dale2025]\n\n“Other” [@dale2025, p. 12]\n\nFirst\n\n" + quote);
  assert.match(notices.pop(), /selects highlights/);

  // Editing one page to match the other leaves two copies of the same block.
  highlights.pop();
  editor.value = "[@dale2025]";
  await insertAll();
  const edited = editor.value.replace("42", "12");
  editor.value = edited;
  await insertAll();
  assert.equal(editor.value, edited);
  assert.match(notices.pop(), /selects highlights/);
});

test("highlights keep the words, skip notes and already quoted text, and cite only known pages", needsIbis, async t => {
  const pages = [];
  function highlights(params) {
    pages.push(params.from);
    return params.from === 0 ? { highlights: [
      { kind: "highlight", text: "* [@fake]  end", page: "2", comment: "My words" },
      { kind: "note", text: "Never quote this" },
    ], next: 2 } : { highlights: [
      { kind: "highlight", text: "Two\r\nlines", page: "iv" },
      { kind: "highlight", text: "No label", page: null },
    ] };
  }
  const { plugin, editor, open } = await passagePicker(t, "insert-highlights", { highlights });
  let dialog = await open();
  assert.deepEqual(pages, [0, 2]);
  const rows = dialog.getSuggestions("");
  assert.equal(rows.length, 4);
  await dialog.onChooseSuggestion(rows[1]);
  assert.equal(editor.value, "[@dale2025]\n\n“\\* \\[\\@fake\\]  end” [@dale2025, p. 2]\n\nMy words");
  dialog = await open();
  await dialog.onChooseSuggestion(dialog.getSuggestions("")[0]);
  assert.equal(editor.value.match(/@fake/g).length, 1);
  assert.match(editor.value, /“Two lines” \[@dale2025, p\. iv\]\n\n“No label” \[@dale2025\]/);
  assert.deepEqual((await IbisPlugin.cited(plugin, editor.value)).rows.map(row => row.key), ["dale2025"]);
  assert.match(notices.pop(), /no page/);
  editor.value = "[@dale2025]";
  dialog = await open();
  const values = dialog.getSuggestions("");
  dialog.chooser = { values, selectedItem: 1 };
  dialog.keys.get("Shift+Enter")({ preventDefault() {} });
  await dialog.onChooseSuggestion(values[2]);
  assert.match(editor.value, /My words\n\n“Two lines”/);
  assert.doesNotMatch(editor.value, /No label/);
  // Typed words or ticked rows are what goes in, never everything.
  editor.value = "[@dale2025]";
  dialog = await open();
  assert.deepEqual(dialog.getSuggestions("lines").map(row => row.page), ["iv"]);
  dialog.chooser = { values: dialog.getSuggestions(""), selectedItem: 2 };
  dialog.keys.get("Shift+Enter")({ preventDefault() {} });
  await dialog.onChooseSuggestion(dialog.getSuggestions("")[0]);
  assert.match(editor.value, /Two lines/);
  assert.doesNotMatch(editor.value, /My words|No label/);
});
