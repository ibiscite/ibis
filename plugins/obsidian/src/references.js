// SPDX-License-Identifier: MIT
class Citing {
  constructor(plugin) {
    this.plugin = plugin;
    this.keys = new Map();
    this.ready = null;
  }

  /** The notes that cite `key`, by path. */
  async notes(key) {
    this.ready ??= this.readAll();
    await this.ready;
    return [...this.keys].filter(([, keys]) => keys.includes(key)).map(([path]) => path).sort();
  }

  async readAll() {
    for (const file of this.plugin.app.vault.getMarkdownFiles()) await this.read(file);
  }

  async read(file) {
    const text = await this.plugin.app.vault.cachedRead(file);
    const keys = text.includes("@") ? keysIn(text) : [];
    if (keys.length) this.keys.set(file.path, keys);
    else this.keys.delete(file.path);
  }

  changed(file) {
    if (this.ready && file instanceof TFile && file.extension === "md") this.read(file).catch(() => {});
  }

  renamed(file, old) {
    const keys = this.keys.get(old);
    this.keys.delete(old);
    if (keys) this.keys.set(file.path, keys);
  }

  deleted(file) {
    this.keys.delete(file.path);
  }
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
    return word("view");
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
      el.createEl("p", { text: word("openANote") });
      return;
    }
    // A tab can change notes while the panel still shows the previous one.
    const {file, editor} = note;
    const read = editor.getValue();
    const current = () => {
      if (this.plugin.note === note && note.file === file && note.editor === editor && editor.getValue() === read)
        return editor;
      new Notice(word("noteChanged"));
    };
    let answer;
    try {
      answer = await cited(this.plugin, read, file?.path);
    } catch (error) {
      if (asked !== this.asked) return;
      el.empty();
      el.createEl("p", { text: [NOT_INSTALLED, NO_LIBRARY_CHOSEN, UPDATE_IBIS, TOO_LONG].includes(error.message) ? error.message : word("noteUnreadable", { reason: error.message }) });
      return;
    }
    if (asked !== this.asked) return;
    // A key half written is not missing yet.
    const typed = keyBeingTyped(note.editor);
    answer.rows = answer.rows.filter((row) => row.status !== "not-found" || row.key !== typed);
    const { entries, help } = answer;
    const zotero = await zoteroLibraries(this.plugin).catch(() => new Set());
    if (asked !== this.asked) return;
    el.empty();
    const missing = answer.rows.filter((row) => row.status === "not-found").length;
    // Worded as the status bar words it.
    const summary = answer.rows.length ? citedSummary(answer.rows.length - missing, missing) : word("citesNothingYet");
    // Obsidian's own pane header: icon buttons with tooltips, as Backlinks and Outline have.
    const head = el.createDiv({ cls: "nav-header ibis-panel-head" });
    const buttons = head.createDiv({ cls: "nav-buttons-container" });
    const button = (icon, label, act) => iconButton(buttons, "clickable-icon nav-action-button", icon, label, act);
    if (entries.length) {
      const text = entries.map((entry) => markdown(entry.runs)).join("\n\n");
      button("copy", word("copyList"), async () => {
        await navigator.clipboard.writeText(text);
        new Notice(word("listCopied"));
      });
      button("list-plus", word("insertListText"), () => current()?.replaceSelection(`${text}\n`));
    }
    if (note.file) button("palette", word("chooseStyle"), () => this.plugin.note?.file && chooseNoteStyle(this.plugin, this.plugin.note.file, this.plugin.note.editor.getValue()));
    if (entries.length) button("clipboard-check", word("copyNote"), () => this.plugin.note && copyFinished(this.plugin, this.plugin.note));
    if (!note.editor.getValue().includes(`\`\`\`${BLOCK}`)) {
      button("list-restart", word("insertLiveList"), () => current()?.replaceSelection(`\`\`\`${BLOCK}\n\`\`\`\n`));
    }
    // A reference note that cites nothing shows only who cites it.
    const reference = note.file && this.app.metadataCache.getFileCache(note.file)?.frontmatter?.citekey;
    if (answer.rows.length || !reference) el.createDiv({ cls: "ibis-panel-summary", text: summary });
    // Marks and keys no library has come first: they are what needs doing.
    for (const mark of openMarks(note.editor)) {
      const row = el.createDiv({ cls: "ibis-reference is-missing" });
      const button = row.createEl("button", { text: mark.words || word("fillMark"), attr: { type: "button", "aria-label": word("fillMark") } });
      button.addEventListener("click", () => {
        if (current()) fillMark(this.plugin, editor, note, mark);
        else this.refresh();
      });
      row.createEl("small", { text: word("onLines", { count: 1, lines: String(mark.from.line + 1) }) });
    }
    for (const row of answer.rows) {
      if (row.status !== "not-found") continue;
      const item = el.createDiv({ cls: "ibis-reference is-missing" });
      card(item, row.key, null);
      this.suggestions(item, row.key, suggestedKeys(help[row.key]), current);
      this.links(item.createEl("small", { cls: "ibis-links" }), row, false);
    }
    const listed = new Set(answer.rows.filter((row) => row.status === "not-found"));
    for (const entry of entries) {
      listed.add(entry.row);
      const item = el.createDiv({ cls: "ibis-reference ibis-entry" });
      runsInto(item.createDiv({ cls: "ibis-entry-text" }), entry.runs);
      this.links(item.createEl("small", { cls: "ibis-links" }), entry.row, zotero.has(entry.row.record.id.library));
    }
    for (const row of answer.rows) {
      if (listed.has(row)) continue;
      const item = el.createDiv({ cls: "ibis-reference" });
      card(item, row.key, row.record, word(row.status === "ambiguous" ? "ambiguous" : "missing"));
      this.links(item.createEl("small", { cls: "ibis-links" }), row, false);
    }
    if (!answer.complete) el.createEl("small", { text: word("partlyRead") });
    await this.citedIn(el, note.file, asked);
  }

  /**
   * Under a missing key, the keys it likely meant, each a button that writes
   * it wherever the note cites the missing one, with Undo.
   */
  suggestions(item, missing, keys, current) {
    if (!keys.length) return;
    const el = item.createEl("small", { cls: "ibis-suggestions" });
    // The sentence around the keys, as the language words it.
    const [before, after = ""] = word("didYouMean", { keys: "\u0000" }).split("\u0000");
    el.appendText(before);
    keys.forEach((key, index) => {
      if (index) el.appendText(", ");
      const button = el.createEl("button", { text: `@${key}`, attr: { type: "button", "aria-label": word("useKey", { key: `@${key}` }) } });
      button.addEventListener("click", () => {
        const editor = current();
        if (editor) changeKey(this.plugin, editor, missing, key).catch((error) => new Notice(error.message));
      });
    });
    el.appendText(after);
  }

  /** For a reference note, the notes in the vault that cite its key. */
  async citedIn(el, file, asked) {
    const key = file && this.app.metadataCache.getFileCache(file)?.frontmatter?.citekey;
    if (typeof key !== "string" || !key) return;
    const paths = (await this.plugin.citing.notes(key)).filter((path) => path !== file.path);
    if (asked !== this.asked) return;
    const section = el.createDiv({ cls: "ibis-cited-in" });
    section.createDiv({ cls: "ibis-panel-summary", text: paths.length ? word("citedIn", { count: paths.length }) : word("citedInNone", { key: `@${key}` }) });
    for (const path of paths) {
      const link = section.createEl("button", {
        cls: "tree-item-self is-clickable ibis-cited-in-note",
        text: path.replace(/\.md$/, ""),
        attr: { type: "button" },
      });
      link.addEventListener("click", (event) => this.app.workspace.openLinkText(path, file.path, Keymap.isModEvent(event)));
    }
  }

  /** A reference's note, Zotero and the lines citing it, as links. */
  links(el, row, inZotero) {
    const parts = [];
    if (row.key && row.record) {
      const open = createEl("a", { text: word("noteLink"), href: "#" });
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
        openInZotero(this.plugin, { id: row.record.id, key: row.key, locator: row.locator });
      });
      parts.push(zotero);
    }
    // The words around the numbers, as the language puts them.
    const [before, after = ""] = word("onLines", { count: row.lines.length, lines: "\u0000" }).split("\u0000");
    const lines = createSpan({ text: before });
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
    lines.appendText(after);
    parts.push(lines);
    parts.forEach((part, index) => {
      if (index) el.appendText(" · ");
      el.appendChild(part);
    });
  }
}

// What Settings says a template may name; `byline` is for Ibis's own.
const TEMPLATE_FIELDS = ["citekey", "title", "authors", "year", "venue", "container", "publisher", "doi", "url", "abstract", "type", "date"];

/** What a template may name, from a record's CSL. */
function fields(key, csl) {
  const people = (csl.author || csl.editor || []).map((name) => name.literal || [name.given, name["dropping-particle"], name["non-dropping-particle"], name.family, name.suffix].filter(Boolean).join(" ")).filter(Boolean);
  const year = csl.issued && csl.issued["date-parts"] && csl.issued["date-parts"][0] && csl.issued["date-parts"][0][0];
  return {
    citekey: key,
    title: csl.title || "",
    authors: people,
    year: Number(year) || "",
    byline: byline(csl, noteWord),
    venue: csl["container-title"] || csl.publisher || "",
    container: csl["container-title"] ? ` · ${csl["container-title"]}` : csl.publisher ? ` · ${csl.publisher}` : "",
    publisher: csl.publisher || "",
    doi: csl.DOI || "",
    url: csl.URL || "",
    abstract: csl.abstract || "",
    type: csl.type || "",
    date: new Date().toISOString().slice(0, 10),
  };
}

/** How many works a note cites, and how many of its keys are not in the libraries. */
function citedSummary(cited, missing) {
  return [word("citedCount", { count: cited }), missing && word("missingCount", { count: missing })].filter(Boolean).join(" · ");
}

/**
 * A template filled in: `{{name}}` becomes the record's value. In the front
 * matter each value is written as a typed YAML value, so Bases can sort and
 * filter on it: a list for authors, a number for the year, a date for
 * `{{date}}`, a quoted string otherwise, and nothing for a missing value. In
 * the text, values are written as the library has them. An unknown name is
 * left as it is.
 */
function fill(template, values) {
  const head = /^---\r?\n[\s\S]*?\r?\n---(\r?\n|$)/.exec(template);
  const swap = (text, typed) => text.replace(/\{\{\s*([a-z]+)\s*\}\}/g, (whole, name) => {
    if (!(name in values)) return whole;
    const value = values[name];
    if (typed) return value === "" ? "" : name === "date" || typeof value === "number" ? String(value) : JSON.stringify(value);
    return Array.isArray(value) ? value.join(", ") : value;
  });
  if (!head) return swap(template, false);
  return swap(head[0], true) + swap(template.slice(head[0].length), false);
}

/** A file name Obsidian accepts for a citation key. */
function noteName(key) {
  return key.replace(/[*"\\/<>:|?#^[\]]/g, "-");
}

/**
 * A reference's note made before, by Ibis or by another plugin, so a vault
 * that came from Zotero Integration or Citations keeps its notes: the
 * notes folder's own, a note whose `citekey` property names the key, or a
 * note named `@key` anywhere, as those plugins name them.
 */
function existingNote(plugin, key) {
  const { vault, metadataCache } = plugin.app;
  const folder = normalizePath(plugin.settings.notes.trim() || "/");
  const own = vault.getAbstractFileByPath(normalizePath(`${folder}/${noteName(key)}.md`));
  if (own) return own;
  const property = vault.getMarkdownFiles?.().find((file) => metadataCache.getFileCache(file)?.frontmatter?.citekey === key);
  if (property) return property;
  return metadataCache.getFirstLinkpathDest?.(`@${noteName(key)}`, "") ?? null;
}

/** Opens the reference's note, making it from the template the first time. */
async function openNote(plugin, key, csl) {
  const { vault, workspace } = plugin.app;
  const folder = normalizePath(plugin.settings.notes.trim() || "/");
  const path = normalizePath(`${folder}/${noteName(key)}.md`);
  let file = existingNote(plugin, key);
  if (!file) {
    let template = TEMPLATE;
    if (plugin.settings.template.trim()) {
      const chosen = vault.getAbstractFileByPath(normalizePath(plugin.settings.template.trim()));
      if (!(chosen instanceof TFile)) return new Notice(word("templateNotFound", { path: plugin.settings.template }));
      template = await vault.read(chosen);
    }
    if (folder !== "/" && !vault.getAbstractFileByPath(folder)) await vault.createFolder(folder);
    // A field the record lacks leaves no run of empty lines behind.
    file = await vault.create(path, fill(template, fields(key, csl)).replace(/\n{3,}/g, "\n\n"));
  }
  if (!(file instanceof TFile)) return new Notice(word("folderNotNote", { path }));
  await workspace.getLeaf(false).openFile(file);
}

/**
 * A base listing the reference notes in the notes folder, newest first, with
 * a second view grouped by type. Bases reads the typed properties the
 * reference note template writes.
 */
function referencesBase(folder) {
  const filters = [folder === "/" ? null : `file.inFolder(${JSON.stringify(folder)})`, 'file.ext == "md"', "citekey"].filter(Boolean);
  const order = ["file.name", "note.title", "note.authors", "note.year", "note.type", "note.venue"];
  const view = (name, extra) => [
    "  - type: table",
    `    name: ${JSON.stringify(name)}`,
    ...extra,
    "    order:",
    ...order.map((column) => `      - ${column}`),
    "    sort:",
    "      - property: note.year",
    "        direction: DESC",
    // Long titles and author lists would otherwise push the year off screen.
    "    columnSize:",
    "      note.title: 320",
    "      note.authors: 200",
  ];
  return [
    "filters:",
    "  and:",
    ...filters.map((filter) => `    - ${JSON.stringify(filter)}`),
    "properties:",
    "  file.name:",
    `    displayName: ${JSON.stringify(word("baseKey"))}`,
    "views:",
    ...view(word("baseAll"), []),
    ...view(word("baseByType"), ["    groupBy:", "      property: note.type", "      direction: ASC"]),
    "",
  ].join("\n");
}

/** Opens the base of reference notes, making it the first time. */
async function openReferencesBase(plugin) {
  const { vault, workspace } = plugin.app;
  const folder = normalizePath(plugin.settings.notes.trim() || "/");
  const path = normalizePath(`${folder}/${word("baseName")}.base`);
  try {
    let file = vault.getAbstractFileByPath(path);
    if (!file) {
      if (folder !== "/" && !vault.getAbstractFileByPath(folder)) await vault.createFolder(folder);
      file = await vault.create(path, referencesBase(folder));
    }
    if (!(file instanceof TFile)) return new Notice(word("folderNotNote", { path }));
    await workspace.getLeaf(false).openFile(file);
  } catch (error) {
    new Notice(error.message);
  }
}

// Notes, quotations and highlights ask for one work, just like Word's Swap.
class NoteModal extends CitationWindow {
  constructor(plugin, chosen, placeholder = word("openNotePlaceholder")) {
    super(plugin);
    this.chosen = chosen;
    this.setTitle?.(placeholder);
  }

  connect() { return noteSession(this.plugin, "one"); }

  handlers() {
    return {
      failed:this.failed,
      shown:scene => { this.scene = scene; },
      close:() => { this.close(); return true; },
      choose:row => {
        if (this.closed) return;
        this.close();
        this.onChooseSuggestion({id:row.id, fingerprint:row.cite, key:row.citation_key, title:row.title})
          .catch(error => new Notice(error.message));
      },
    };
  }

  async onChooseSuggestion(item) {
    if (this.chosen) return this.chosen(item);
    if (!item.key) return new Notice(word("noKeyToName"));
    const record = await this.plugin.engine.call("show", {item:{by:"id",value:item.id}});
    if (record.fingerprints?.cite !== item.fingerprint) throw Error(word("noteChanged"));
    await openNote(this.plugin, item.key, plain(record,record.title).csl);
  }
}

// The key under the cursor names more than one paper. These are the exact
// candidates the engine returned, with their library names.
class SharedKeyModal extends SuggestModal {
  constructor(plugin, chosen, placeholder, options) {
    super(plugin.app);
    this.options = options;
    this.chosen = chosen;
    this.setPlaceholder(placeholder);
  }

  getSuggestions(query) {
    return this.options.filter(item => `${item.title} ${item.details}`.toLowerCase().includes(query.toLowerCase()));
  }

  renderSuggestion(item, el) {
    el.createEl("div", { text: item.title });
    el.createEl("small", { text: [item.details, item.key].filter(Boolean).join(" · ") });
  }

  onChooseSuggestion(item) { return this.chosen(item); }
}
