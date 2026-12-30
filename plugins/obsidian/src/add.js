// SPDX-License-Identifier: MIT
/**
 * The DOI, arXiv ID or ISBN a whole search names, as `lookup` takes it; null
 * for any other search. Only these are offered for looking up online.
 */
function identifierIn(query) {
  const text = query.trim();
  // A link goes to Ibis whole: only Ibis knows which part of it is the DOI.
  if (/^https?:\/\/(?:dx\.|www\.)?doi\.org\/10\.\d{4,9}\/\S+$/i.test(text)) return text.replace(/[.,;]+$/, "");
  const doi = /^(?:doi:\s*)?(10\.\d{4,9}\/\S+)$/i.exec(text);
  if (doi) return doi[1].replace(/[.,;]+$/, "");
  const arxiv = /^(?:arxiv:\s*|https?:\/\/arxiv\.org\/abs\/)(\d{4}\.\d{4,5}(?:v\d+)?)$/i.exec(text);
  if (arxiv) return `arXiv:${arxiv[1]}`;
  const isbn = /^(?:isbn:?\s*)?([\d][\d -]{8,15}[\dX])$/i.exec(text);
  const digits = isbn?.[1].replace(/[ -]/g, "");
  if (digits && /^(\d{9}[\dX]|97[89]\d{10})$/i.test(digits)) return `ISBN ${digits}`;
  return null;
}

/**
 * Where a looked-up reference is added: the first .bib file named, else
 * Zotero; with neither named, the library the Ibis app adds to, such as the
 * file its Welcome made for someone with no reference manager.
 */
function destination(plugin) {
  const bib = libraryFiles(plugin).find((file) => /\.bib(tex)?$/i.test(file));
  if (bib) return { kind: "bibtex", path: bib };
  if (plugin.settings.zotero) return { kind: "zotero" };
  if (!libraryFiles(plugin).length) return { kind: "library" };
  return null;
}

function undoNotice(message, action) {
  let button;
  const notice = new Notice(
    createFragment((el) => {
      el.appendText(`${message} `);
      button = el.createEl("button", { text: word("undo"), attr: { type: "button" } });
    }),
    6000,
  );
  button.addEventListener("click", () => {
    button.disabled = true;
    notice.hide();
    return action();
  });
}

/** Says what was added, with Undo while the addition is as Ibis wrote it. */
function addedNotice(plugin, key, library, undo) {
  undoNotice(word("added", { key: `@${key}`, library }), async () => {
    try {
      const { claims } = await plugin.engine.call("undo", { undo });
      const state = claims?.length === 1 && claims[0].is;
      const message = state === "taken-back" ? "addUndone" : state === "gone" ? "addGone" : "addUnknown";
      new Notice(word(message, { key: `@${key}` }));
    } catch (error) {
      new Notice(error.message);
    }
  });
}

/** Words for a failed lookup or addition, from the reason Ibis gives. */
function onlineProblem(error) {
  if (error.data?.reason === "online-actions-off") return word("onlineOff");
  if (error.data?.reason === "online-service-off") return word("serviceOff");
  // Ibis's app has several libraries that take additions and the plugin names none.
  if (error.data?.refusal === "no-target") return word("addWhere");
  return error.message;
}

/** Shows what an addition writes, and makes it only on the person's yes. */
class AddModal extends Modal {
  constructor(app, preview, library, done) {
    super(app);
    this.preview = preview;
    this.library = library;
    this.done = done;
    this.answered = false;
  }

  onOpen() {
    this.titleEl.setText(word("addTo", { library: this.library }));
    this.contentEl.addClass("ibis-add");
    this.contentEl.createEl("pre", { cls: "ibis-add-entry", text: this.preview.contents.trim() });
    const buttons = this.contentEl.createDiv({ cls: "modal-button-container" });
    buttons.createEl("button", { cls: "mod-cta", text: this.preview.changes?.apply || word("addTo", { library: this.library }) }).addEventListener("click", () => this.answer(true));
    buttons.createEl("button", { text: word("cancel") }).addEventListener("click", () => this.answer(false));
  }

  answer(yes) {
    this.answered = true;
    this.close();
    this.done(yes);
  }

  onClose() {
    this.contentEl.empty();
    if (!this.answered) this.done(false);
  }
}

function compositionKey(event) {
  return event?.isComposing || event?.keyCode === 229;
}

function iconButton(el, cls, icon, label, action) {
  const button = el.createEl("button", { cls, attr: { type: "button", "aria-label": label, title: label } });
  setIcon(button, icon);
  button.addEventListener("click", action);
  return button;
}

function selectedRow(modal) {
  const chooser = modal.chooser;
  return chooser?.values?.[chooser.selectedItem];
}
