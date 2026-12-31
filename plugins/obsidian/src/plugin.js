// SPDX-License-Identifier: MIT
class IbisPlugin extends Plugin {
  async onload() {
    await this.loadSettings();
    if (!DESKTOP) {
      if (word("languagePreview")) this.addSettingTab(new IbisSettings(this));
      return this.readOnly();
    }
    this.found = null;
    this.engine = vaultLibraries(this);
    // For other plugins and scripts: app.plugins.plugins.ibis.api.v1.
    this.api = { v1: api(this) };
    const insert = (editor, view) => new CitationWindow(this, editor, view).open();
    this.addCommand({
      id: "insert-citation",
      name: word("insertCitation"),
      editorCallback: insert,
    });
    addIcon("ibis-citation", IBIS_RIBBON_ICON);
    this.addRibbonIcon("ibis-citation", `${this.manifest.name}: ${word("insertCitation")}`, () => {
      const view = this.app.workspace.getActiveViewOfType(MarkdownView);
      if (view?.getMode() !== "source") return new Notice(word("openNoteToCite"));
      insert(view.editor, view);
    });
    this.addCommand({
      id: "fill-next-mark",
      name: word("fillMark"),
      editorCallback: (editor, view) => fillNextMark(this, editor, view),
    });
    this.addCommand({
      id: "edit-citation",
      name: word("editCitationAtCursor"),
      // Offered only with the cursor in a citation.
      editorCheckCallback: (checking, editor, view) => {
        const cursor = editor.getCursor("from");
        if (!onCitation(editor.getLine(cursor.line), cursor.ch)) return false;
        if (!checking) editCitation(this, editor, view);
        return true;
      },
    });
    this.addCommand({
      id: "insert-live-reference-list",
      name: word("insertLiveList"),
      editorCallback: (editor) => editor.replaceSelection(`\`\`\`${BLOCK}\n\`\`\`\n`),
    });
    this.addCommand({
      id: "insert-reference-list",
      name: word("insertList"),
      editorCallback: async (editor, view) => {
        try {
          const { text, check } = noteTarget(this, editor);
          const { entries } = await cited(this, text, view.file?.path);
          if (!entries.length) return new Notice(word("citesNothing"));
          check();
          editor.replaceSelection(`${entries.map((entry) => markdown(entry.runs)).join("\n\n")}\n`);
        } catch (error) {
          new Notice(error.message);
        }
      },
    });
    this.addCommand({
      id: "open-reference-note",
      name: word("openReferenceNote"),
      callback: () => openNoteAtCursor(this),
    });
    this.addCommand({
      id: "open-references-base",
      name: word("openReferencesBase"),
      callback: () => openReferencesBase(this),
    });
    this.addCommand({
      id: "open-reference",
      name: word("openReference"),
      editorCallback: editor => openReference(this, editor),
    });
    this.addCommand({
      id: "insert-highlights",
      name: word("insertHighlights"),
      editorCallback: editor => insertHighlights(this, editor),
    });
    this.addCommand({
      id: "quote-from-pdf",
      name: word("quoteFromPdf"),
      editorCallback: (editor) => quoteFromPdf(this, editor),
    });
    this.addCommand({
      id: "choose-note-style",
      name: word("chooseStyle"),
      editorCallback: (editor, view) => view.file && chooseNoteStyle(this, view.file, editor.getValue()),
    });
    this.addCommand({
      id: "copy-note-formatted",
      name: word("copyNote"),
      editorCallback: (_editor, view) => copyFinished(this, view),
    });
    this.addCommand({
      id: "show-references",
      name: word("showReferences"),
      callback: () => this.reveal(),
    });
    this.registerEditorSuggest(new KeySuggest(this));
    // Right-clicking a citation offers to edit it and to open its note.
    this.registerEvent(
      this.app.workspace.on("editor-menu", (menu, editor, view) => {
        const cursor = editor.getCursor("from");
        const line = editor.getLine(cursor.line);
        if (!onCitation(line, cursor.ch)) return;
        menu.addItem((item) => item.setTitle(word("editCitation")).setIcon("quote").onClick(() => editCitation(this, editor, view)));
        const found = keyAt(line, cursor.ch);
        const title = found ? word("openReferenceFor", { key: `@${found.key}` }) : word("openReference");
        menu.addItem(item => item.setTitle(title).setIcon("external-link").onClick(() => openReference(this, editor)));
        if (found) menu.addItem((item) => item.setTitle(word("openNoteFor", { key: `@${found.key}` })).setIcon("file-text").onClick(() => openNoteAtCursor(this)));
      }),
    );
    // Each note as the chosen style prints it, for the last few texts read.
    this.written = new Map();
    this.parts = new Map();
    this.registerMarkdownPostProcessor((el, ctx) => renderCitations(this, el, ctx));
    // A live reference list: a code block named ibis-bibliography.
    this.blocks = new Set();
    this.registerMarkdownCodeBlockProcessor(BLOCK, (source, el, ctx) => ctx.addChild(new Bibliography(this, el, source, ctx.sourcePath)));
    const preview = livePreview(this);
    if (preview) this.registerEditorExtension(preview);
    this.tab = new IbisSettings(this);
    this.addSettingTab(this.tab);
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
    this.citing = new Citing(this);
    this.registerEvent(this.app.vault.on("modify", (file) => this.citing.changed(file)));
    this.registerEvent(this.app.vault.on("create", (file) => this.citing.changed(file)));
    this.registerEvent(this.app.vault.on("rename", (file, old) => {
      this.citing.renamed(file, old);
      if (DESKTOP) moveShown(this, old, file.path);
    }));
    this.registerEvent(this.app.vault.on("delete", (file) => {
      this.citing.deleted(file);
      if (DESKTOP) moveShown(this, file.path, null);
    }));
    this.registerEvent(this.app.workspace.on("layout-change", () => {
      for (const leaf of this.app.workspace.getLeavesOfType(VIEW)) {
        if (leaf.view instanceof ReferencesView && leaf.view.stale && leaf.view.containerEl.isShown?.() !== false) leaf.view.refresh();
      }
      this.followNote();
    }));
    // The panel follows the note being written, and its edits once typing pauses.
    this.registerEvent(this.app.workspace.on("active-leaf-change", () => this.followNote()));
    // A note opened in the same tab keeps its view, so follow the file too.
    this.registerEvent(this.app.workspace.on("file-open", () => {
      this.followNote();
      this.refresh(0);
    }));
    this.registerEvent(this.app.workspace.on("editor-change", (_editor, info) => {
      if (info === this.note) this.refresh(600);
    }));
    // Once the cursor leaves a key half written, it counts like any other.
    this.registerDomEvent(window.document, "selectionchange", () => {
      if (this.unsettled && !keyBeingTyped(this.note?.editor)) this.refresh(0);
    });
    // A style, language or history choice made in Ibis meanwhile.
    this.registerDomEvent(window, "focus", () => this.followIbis());
    // The status bar counts what the note cites; a click opens the panel.
    this.status = this.addStatusBarItem();
    this.status.addClass("mod-clickable", "ibis-status");
    this.registerDomEvent(this.status, "click", () => this.reveal());
    this.app.workspace.onLayoutReady(() => {
      this.followNote();
      this.refresh(0);
    });
  }

  /** Asks what is chosen in Ibis now, and draws the notes again when that changes how they read. */
  async followIbis() {
    if (!this.choices) return;
    const changed = await follow(this, (method, params) => this.engine.call(method, params)).catch(() => false);
    if (!changed) return;
    this.restyle();
    this.refresh(0);
  }

  /**
   * Turned on by the person, not at a start: say once that Ibis answers, or
   * what to do first, so a missing app or library shows before the first @.
   */
  async onUserEnable() {
    if (!DESKTOP) return;
    try {
      const { libraries } = await this.engine.call("libraries", { action: "list" });
      if (!libraries.length) return new Notice(NO_LIBRARY_CHOSEN, 15_000);
      new Notice(word(this.settings.suggest && this.settings.trigger === "@" ? "ready" : "readyInsert"));
    } catch (error) {
      new Notice(error.message, 15_000);
    }
  }

  /**
   * Callouts, table cells and Canvas cards that Live Preview drew keep their
   * own copy; draws each again from what Obsidian drew, for one note or all.
   */
  redrawParts(path) {
    for (const [el, part] of this.parts) {
      if (!el.isConnected) this.parts.delete(el);
      else if (path == null || part.ctx.sourcePath === path) renderCitations(this, el, part.ctx, true);
    }
  }

  /**
   * On a phone or tablet: each citation and live reference list as a
   * computer with Ibis last read the note, which data.json brings over.
   */
  readOnly() {
    this.written = new Map();
    this.parts = new Map();
    this.blocks = new Set();
    this.registerMarkdownPostProcessor((el, ctx) => renderCitations(this, el, ctx));
    this.registerMarkdownCodeBlockProcessor(BLOCK, (source, el, ctx) => ctx.addChild(new Bibliography(this, el, source, ctx.sourcePath)));
    const preview = livePreview(this);
    if (preview) this.registerEditorExtension(preview);
  }

  /** Shows every open note's citations again, as the style now reads. */
  restyle() {
    this.written.clear();
    this.redrawParts();
    for (const block of this.blocks) block.render();
    this.restyleEditors?.();
    this.app.workspace.iterateAllLeaves((leaf) => {
      if (leaf.view instanceof MarkdownView) leaf.view.previewMode?.rerender(true);
    });
  }

  /**
   * The note the panel and the status bar are about: the one in front, else the
   * last one, while it is open. Obsidian names a note before its words are
   * there, so it is read again once they are.
   */
  followNote() {
    const { workspace } = this.app;
    const open = workspace.getLeavesOfType("markdown").map((leaf) => leaf.view);
    const last = [this.note, workspace.getMostRecentLeaf?.()?.view].find((view) => view instanceof MarkdownView && open.includes(view));
    const note = workspace.getActiveViewOfType(MarkdownView) || last || null;
    if (note === this.note && note?.editor?.getValue() === this.read && !this.unsettled) return;
    this.note = note;
    this.refresh(0);
  }

  refresh(wait) {
    window.clearTimeout(this.waiting);
    this.waiting = window.setTimeout(() => {
      this.read = this.note?.editor?.getValue();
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
      // The panel says why.
    }
    if (asked !== this.counted || !this.status) return;
    const missing = new Set((found?.citations || []).flatMap((one) => one.missing));
    const typed = keyBeingTyped(note?.editor);
    this.unsettled = missing.delete(typed);
    // Each work cited once, written in the style or not, as the panel counts them.
    const keys = new Set((found?.citations || []).flatMap((one) => one.cited.cites.map((cite) => cite.key)));
    if (this.unsettled) keys.delete(typed);
    const works = [...keys].filter((key) => !missing.has(key)).length;
    if (!works && !missing.size) {
      this.status.empty();
      this.status.hide?.();
      return;
    }
    this.status.show?.();
    this.status.setText(citedSummary(works, missing.size));
    this.status.toggleClass?.("is-missing", missing.size > 0);
    this.status.setAttr?.("aria-label", word("showReferences"));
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
    this.shown = data.shown && typeof data.shown === "object" ? data.shown : {};
  }

  async saveSettings() {
    const { command, ...synced } = this.settings;
    this.app.saveLocalStorage(LOCAL_COMMAND, command || null);
    await this.saveData({ ...synced, shown: this.shown });
  }

  /** Saves the citations kept for phones and tablets once reading settles. */
  saveShown() {
    window.clearTimeout(this.savingShown);
    this.savingShown = window.setTimeout(() => this.saveSettings().catch(() => {}), 5000);
  }

  /** Another device changed data.json through sync. */
  async onExternalSettingsChange() {
    await this.loadSettings();
    this.apply();
    if (this.tab?.containerEl.isShown?.()) this.tab.redraw();
  }

  /** Starts over with the settings as they are now. */
  apply() {
    this.found = null;
    this.engine?.stop();
    this.restyle();
    this.refresh(600);
  }

  onunload() {
    this.glow = null;
    for (const timer of [this.waiting, this.savingShown, this.typing]) window.clearTimeout(timer);
    this.engine?.stop();
  }
}

module.exports = IbisPlugin;
module.exports.keyAt = keyAt;
module.exports.keyPlaces = keyPlaces;
module.exports.existingNote = existingNote;
module.exports.suggestedKeys = suggestedKeys;
module.exports.changeKey = changeKey;
module.exports.identifierIn = identifierIn;
module.exports.QuoteModal = QuoteModal;
module.exports.onlineProblem = onlineProblem;
module.exports.cited = cited;
module.exports.citedSummary = citedSummary;
module.exports.fill = fill;
module.exports.Citing = Citing;
module.exports.referencesBase = referencesBase;
module.exports.fields = fields;
module.exports.noteName = noteName;
module.exports.citationAt = citationAt;
module.exports.KeySuggest = KeySuggest;
module.exports.markdown = markdown;
module.exports.written = written;
module.exports.noteStyle = noteStyle;
module.exports.blockOptions = blockOptions;
module.exports.blockText = blockText;
module.exports.api = api;
module.exports.onCitation = onCitation;
module.exports.editCitation = editCitation;
module.exports.openMarks = openMarks;
module.exports.withoutProperties = withoutProperties;
module.exports.keysIn = keysIn;
module.exports.citationSpan = citationSpan;
