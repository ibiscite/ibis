// SPDX-License-Identifier: MIT
const language = LANGUAGES[require("obsidian").getLanguage?.()] || "en-US";
const catalogue = {...(SCENES[language] || SCENES["en-US"]), terms:WORDS_HERE.locatorTerms};

async function noteSession(plugin, choose) {
  const link = await plugin.engine.picker();
  const opening = () => ({
    app: APP_ID, language, choose, summoned:true, presentation:{word_pane:true},
    vault:link.vault,
  });
  const session = pickerSession(opening, link.call, word("stoppedUnexpectedly"), link);
  return {...session, close() { session.close(); link.close(); }};
}

const rowsOf = scene => scene.sections.flatMap(section => section.rows);
const settledScene = scene => !scene.searching && !scene.citation?.writing && scene.pane !== "pending";
const onReference = (id, reference) => ({touch:"button", id, on:{at:"reference", reference}});

async function recentRows(plugin) {
  const session = await noteSession(plugin);
  try {
    session.watch({draw() {}, assign() {}, failed() {}});
    await session.open();
    const scene = await session.waitFor(settledScene);
    return rowsOf(scene).filter(row => row.citation_key).map(row => ({
      id:row.id, fingerprint:row.cite, key:row.citation_key, title:row.title, details:row.full_byline,
    }));
  } finally { session.close(); }
}

// Open an existing Markdown citation on the shelf. The service read its
// ranges and keys. Match both the record and the citation fingerprint before
// each Add, then address Details by occurrence.
async function restoreCitation(session, originals, focus) {
  let scene;
  const form = item => item.suppress ? "year-only" : item.narrative ? "narrative" : null;
  const button = async (id, index) => {
    scene = await session.act(scene, onReference(id, index));
  };
  for (const [index, item] of originals.entries()) {
    const refuse = () => Error(word("notInLibrariesToEdit", {key:"@" + item.key}));
    await session.type(item.key);
    scene = await session.waitFor(next => next.field.typed === session.typed() && settledScene(next));
    const row = rowsOf(scene).findIndex(row => sameItem(row.id,item.id) && row.cite === item.fingerprint);
    if (row < 0) throw refuse();
    if (scene.marked !== row) scene = await session.act(scene, {touch:"row", row});
    if (scene.marked !== row) throw refuse();
    scene = await session.act(scene, {touch:"button", id:"add"});
    const refs = scene.citation?.references;
    if (refs?.length !== index + 1 || !sameItem(refs[index].item,item.id)) throw refuse();
    if (item.locator || item.prefix || item.suffix || item.narrative || item.suppress) {
      await button("details",index);
      if (scene.panel?.reference !== index) throw refuse();
      const details = {locator:item.locator, prefix:item.prefix, suffix:item.suffix,
        form:form(item)};
      // Each Details press only changes the one named field.
      for (const [control, value] of [["locator-kind",item.locator], ["locator-value",item.locator],
        ["prefix",item.prefix], ["suffix",item.suffix], ["show-as",details.form]]) {
        if (!value) continue;
        scene = await session.act(scene, {touch:"details", reference:index, control,
          locator_kind:item.locator?.term || "page", details});
      }
      scene = await session.act(scene, {touch:"button", id:"escape"});
    }
  }
  const index = originals.findIndex(item => item.key === focus);
  if (index >= 0) await button("details",index);

  // A command can settle without applying an edit. Never let a later change
  // replace the original citation until every occurrence has been restored.
  const refs = scene.citation?.references;
  if (refs?.length !== originals.length || originals.some((item, i) => {
    const ref = refs[i], details = ref.details;
    return !ref.added || !sameItem(ref.item,item.id)
      || (details.locator?.term ?? null) !== (item.locator?.term ?? null)
      || (details.locator?.value ?? null) !== (item.locator?.value ?? null)
      || (details.prefix || "") !== item.prefix || (details.suffix || "") !== item.suffix
      || (details.form === "normal" ? null : details.form ?? null) !== form(item);
  }) || index >= 0 && (scene.panel?.panel !== "details" || scene.panel.reference !== index)) {
    throw Error(word("noCitation"));
  }
  return scene;
}

class CitationWindow extends Modal {
  constructor(plugin, editor, view, target, originals = [], focus) {
    super(plugin.app);
    this.plugin = plugin;
    this.editor = editor;
    this.target = target ?? (editor && noteTarget(plugin, editor, view));
    this.originals = originals;
    this.focusKey = focus;
    this.here = keysIn(this.target?.text || "").slice(0,12);
    this.paperKeys = new Map(originals.map(item => [JSON.stringify(item.id),item.key]));
    this.marks = (target?.mark || "").split(";").map(part => part.trim()).filter(Boolean);
    this.failed = error => { if (!this.closed) new Notice(error.message); };
  }

  connect() { return noteSession(this.plugin); }
  async restore() {
    if (!this.originals.length) return;
    this.initial = this.signature(await restoreCitation(this.session, this.originals, this.focusKey));
  }

  signature(scene = this.scene) {
    return JSON.stringify(scene?.citation?.references.map(({item,details}) => [item,details]));
  }

  async onOpen() {
    try {
      this.session = await this.connect();
      if (this.closed) return this.session.close();
      this.contentEl.inert = true;
      const handlers = this.handlers();
      this.view = mountScene(this.contentEl, this.session, catalogue, handlers);
      if (!handlers.choose) {
        this.instructions = this.contentEl.ownerDocument.createElement("small");
        this.instructions.className = "ibis-key-help";
        this.contentEl.append(this.instructions);
      }
      await this.session.open();
      await this.restore();
      if (this.marks.length) this.view.search(this.marks.shift());
      this.contentEl.inert = false;
      if (!this.focusKey) this.view.input.focus();
      else this.contentEl.querySelector(".locator-value")?.focus();
    } catch (error) {
      this.failed(error);
      this.close();
    }
  }

  onEscapeKey(event) {
    if (!this.scene?.panel) return super.onEscapeKey(event);
    event.preventDefault();
    this.view.click("escape");
  }

  handlers() {
    return {
      failed:this.failed,
      showKeys:true,
      queryText:text => text.replace(/^\s*-(?=\S)/u, ""),
      prepare:async (scene, what) => {
        if (scene.panel || !["cite","add"].includes(what.id)) return scene;
        const ready = await this.authorForm(scene);
        if (!this.marks.length) return ready;
        const count = s => s.citation?.references.filter(ref => ref.added).length ?? 0;
        const next = await this.session.act(ready, {touch:"button",id:"add"});
        if (count(next) > count(scene)) this.view.search(this.marks.shift());
        return null;
      },
      close:() => { this.close(); return true; },
      write:(delivery, begin, pressed) => {
        const unchanged = this.initial && this.signature(pressed) === this.initial;
        const warning = (pressed ?? this.scene)?.citation?.left_out;
        const result = this.insert(unchanged ? {...delivery, text:this.target.original} : delivery, begin);
        if (!unchanged && warning) new Notice(warning);
        return result;
      },
      written:() => this.close(),
      shown:(scene, row) => {
        this.scene = scene;
        this.actions(scene, row);
      },
      key:(event, scene) => {
        if (event.key !== "Enter") return false;
        if (scene.panel?.panel === "details" && !(event.ctrlKey || event.metaKey)) {
          if (!event.repeat) {
            const keep = scene.panel.close;
            this.session.act(scene, {touch:"button",id:keep}).then(next => {
              if (!event.shiftKey && !event.altKey && !next.panel && next.main === "cite") this.view.click(next.main);
            }).catch(this.failed);
          }
          return true;
        }
        if (event.shiftKey) return false;
        if (event.altKey && !scene.panel) {
          const reference = scene.citation?.references.findIndex(ref => sameItem(ref.item, this.paper?.id));
          if (reference >= 0 && !event.repeat) this.view.click("details",{at:"reference",reference});
          return true;
        }
        if (event.ctrlKey || event.metaKey) {
          if (!event.repeat && this.paper) void openPaper(this.plugin, this.paper);
          return true;
        }
        if (!scene.panel && this.identifier) {
          if (!event.repeat) void this.lookUp(this.identifier);
          return true;
        }
        return false;
      },
    };
  }

  // Obsidian's -key shorthand presses Show As on the exact typed work.
  // Refuse to send if the query or selection changed during these turns.
  async authorForm(scene) {
    if (!/^\s*-(?=\S)/u.test(this.view.input.value)) return scene;
    const reference = scene.citation?.references.findIndex(ref => !ref.added);
    const ref = scene.citation?.references[reference];
    if (!ref || scene.field.typed !== this.session.typed()) throw Error(word("noCitation"));
    const press = (s, what) => this.session.act(s, what);
    let next = await press(scene, onReference("details",reference));
    if (next.panel?.reference !== reference) throw Error(word("noCitation"));
    next = await press(next, {touch:"details", reference, control:"show-as",
      locator_kind:ref.locator_kind, details:{...ref.details,form:"year-only"}});
    next = await press(next, {touch:"button",id:"escape"});
    const changed = next.citation?.references[reference];
    if (scene.field.typed !== this.session.typed() || !sameItem(changed?.item,ref.item)
        || changed.details.form !== "year-only") throw Error(word("noCitation"));
    return next;
  }

  actions(scene, row) {
    const {actions, input, context} = this.view;
    if (!scene.panel && !input.value && this.here.length) {
      const links = input.ownerDocument.createElement("div");
      links.textContent = word("inThisNote") + " ";
      for (const key of this.here) {
        const button = input.ownerDocument.createElement("button");
        button.type = "button";
        button.textContent = "@" + key;
        button.onclick = () => this.view.search(key);
        links.append(button);
      }
      context.append(links);
    }
    if (this.instructions) {
      const open = scene.panel?.panel === "details";
      this.instructions.textContent = [
        "↵ " + word(this.originals.length ? "keyUpdate" : "keyInsert"),
        "Shift ↵ " + word(open ? "keyKeep" : "keyAdd"),
        MOD + " ↵ " + word("keyOpen"),
        !open && ALT + " ↵ " + word("keyDifferently"),
        "Esc " + word(open ? "keyBack" : "keyCancel"),
      ].filter(Boolean).join(" · ");
    }
    // Keep native button focus while the engine sends another drawing.
    const buttons = this.noteActions ??= new Map();
    const used = new Set();
    const button = (id, label, action) => {
      used.add(id);
      let node = buttons.get(id);
      if (!node) {
        node = actions.ownerDocument.createElement("button");
        node.className = "note-action";
        node.type = "button";
        buttons.set(id, node);
        actions.append(node);
      }
      node.textContent = label;
      node.onclick = action;
      return node;
    };
    this.identifier = !scene.panel && !scene.searching && scene.empty && identifierIn(input.value);
    if (this.identifier) {
      const identifier = this.identifier;
      const lookup = button("lookup:" + identifier, word("lookUp",{id:identifier}), () => this.lookUp(identifier));
      lookup.title = word("lookUpAbout");
    }
    const refs = scene.citation?.references || [];
    const ref = scene.panel?.panel === "details" ? refs[scene.panel.reference] :
      refs.find(ref => sameItem(ref.item, row?.id)) ?? (!row && refs.length === 1 ? refs[0] : null);
    const id = ref?.item ?? row?.id;
    const key = sameItem(row?.id,id) ? row.citation_key : this.paperKeys.get(JSON.stringify(id));
    if (row?.citation_key) this.paperKeys.set(JSON.stringify(row.id),row.citation_key);
    this.paper = key && {id,key,locator:ref?.details.locator};
    if (this.paper && (!scene.panel || scene.panel.panel === "details")) {
      const paper = this.paper;
      const identity = JSON.stringify(paper.id);
      button("open:" + identity, word("keyOpen"), () => openPaper(this.plugin, paper));
      if (refs.length <= 1) button("link:" + identity, word("linkNote"), () => this.link(paper));
    }
    for (const [id, node] of buttons) {
      if (used.has(id)) continue;
      if (node === node.ownerDocument.activeElement) {
        const locator = scene.panel?.panel === "details" && this.contentEl.querySelector(".locator-value");
        (locator || input).focus();
      }
      node.remove();
      buttons.delete(id);
    }
  }

  // A failed transaction can throw after applying its changes. Only a proven
  // unchanged target is eligible for another attempt. No await after check().
  insert({action, text, before}, begin = () => {}) {
    if (action !== "send-to-editor" || this.closed || this.consumed || !text) throw Error(word("noteChanged"));
    // Markdown emphasis in the person's prefix or suffix stays Markdown.
    if (text !== this.target?.original) text = text.replace(/\\([*_])((?:(?!\\\1)[^\n])+)\\\1/gu, "$1$2$1");
    text = (before || "") + text;
    const target = this.target;
    target?.check();
    const reset = begin();
    this.consumed = true;
    if (!target) {
      this.answer(text);
      return text;
    }
    if (target.original === text) return text;
    const {from,to} = target;
    const lines = text.split("\n");
    const caret = {line:from.line + lines.length - 1, ch:(lines.length === 1 ? from.ch : 0) + lines.at(-1).length};
    try {
      this.editor.transaction({changes:[{from,to,text}], selection:{from:caret}});
    } catch (error) {
      target.check();
      this.consumed = false;
      reset?.();
      throw error;
    }
    if (!target.original) this.plugin.glow?.(this.editor, from, [[0,text]]);
    return text;
  }

  link(item) {
    try {
      this.insert({action:"send-to-editor", text:noteLink(this.plugin,item.key)});
      this.close();
    } catch (error) { this.failed(error); }
  }

  onClose() {
    this.closed = true;
    this.session?.close();
    this.answer?.(null);
  }

  async lookUp(identifier) {
    if (this.looking) return;
    this.looking = true;
    const reopen = query => {
      this.looking = false;
      if (!this.closed) this.view.search(query);
    };

    const where = destination(this.plugin);
    if (!where) {
      new Notice(word("addWhere"));
      return reopen(identifier);
    }
    try {
      const found = await this.plugin.engine.call("lookup", { identifier });
      const first = await this.plugin.engine.call("add", { record: found.record, destination: where });
      // The search that opens again: the key it now has, else the identifier.
      const keyOf = (record) => record?.citation_keys?.[0]?.value;
      if (first.destination === "existing") return reopen(keyOf(first.record) || identifier);
      // The library by the name the person knows, as the change names it.
      const library = first.preview.changes?.file || "Zotero";
      const yes = await new Promise((resolve) => new AddModal(this.plugin.app, first.preview, library, resolve).open());
      if (!yes) return reopen(identifier);
      const added = await this.plugin.engine.call("add", { record: found.record, destination: where, confirm: first.preview.changes.confirm });
      const key = added.key || keyOf(added.record);
      if (key && added.undo) addedNotice(this.plugin, key, library, added.undo);
      reopen(key || identifier);
    } catch (error) {
      new Notice(onlineProblem(error));
      reopen(identifier);
    }
  }
}

function pick(plugin) {
  return new Promise(resolve => {
    const modal = new CitationWindow(plugin);
    modal.answer = resolve;
    modal.open();
  });
}
