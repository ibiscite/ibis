// SPDX-License-Identifier: MIT
/**
* Quotes a reference's PDF: the reference under the cursor, or one searched
 * for, then words typed find passages in its text. The passage chosen goes
 * in quoted, cited with the printed page it is on.
 */
async function quoteFromPdf(plugin, editor) {
  const target = noteTarget(plugin, editor);
  const start = async (item) => {
    try {
      const answer = await plugin.engine.call("attachments", { item: { by: "id", value: item.id } });
      const pdf = answer.attachments.find((one) => one.media_type === "application/pdf" && one.text === "available");
      if (!pdf) return new Notice(word("quoteNoPdf", { key: item.key || item.title }));
      new QuoteModal(plugin, editor, target, item, pdf.id).open();
    } catch (error) {
      new Notice(error.message);
    }
  };
  return chooseSource(plugin, editor, target, start);
}

async function chooseSource(plugin, editor, target, start) {
  const cursor = target.from;
  const found = keyAt(editor.getLine(cursor.line), cursor.ch);
  if (found) {
    try {
      const shown = await lookUp(plugin, found.key, true, start);
      if (shown !== null) return shown && start(reference({ item: shown }));
    } catch (error) {
      return new Notice(error.message);
    }
  }
  new NoteModal(plugin, start, word("quoteReferencePlaceholder")).open();
}

/** Keep the person's words out of Markdown links, emphasis and citations. */
function literalText(text) {
  return text.replace(/\r\n?|\n/gu, " ").replace(/^-|[\\`*_{}\[\]<>@#!|~^$=%]/gu, "\\$&");
}

function quotedWords(text) {
  // Strip the catalogue's direction marks before substituting the person's text.
  return noteWord("quoted", { quote: "\0" }).replace("\0", () => literalText(text));
}

async function insertHighlights(plugin, editor) {
  const target = noteTarget(plugin, editor);
  return chooseSource(plugin, editor, target, async item => {
    try {
      const rows = [];
      let from = 0;
      do {
        const answer = await plugin.engine.call("highlights", { item: { by: "id", value: item.id }, from });
        for (const mark of answer.highlights) {
          if (mark.kind !== "highlight" || !mark.text?.trim()) continue;
          rows.push({ ...mark, quote: quotedWords(mark.text) });
        }
        from = answer.next;
      } while (from != null);
      target.check();
      if (!rows.length) return new Notice(word("noHighlights", { key: item.key || item.title }));
      new HighlightModal(plugin, editor, target, item, rows).open();
    } catch (error) {
      new Notice(error.message);
    }
  });
}

// Match the citation and its comment together before trying the citation alone.
// A format that omits pages can print two distinct highlights the same way.
function missingHighlights(text, highlights, key) {
  text = text.replace(/\r\n/g, "\n");
  const missing = new Set(highlights);
  const wanted = new Map();
  for (const mark of highlights) {
    if (!wanted.has(mark.block)) wanted.set(mark.block, []);
    wanted.get(mark.block).push(mark);
  }
  const uncertain = new Set();
  for (const quote of new Set(highlights.map(mark => mark.quote))) {
    // Older notes left a leading dash or all Markdown unescaped.
    for (const spelling of new Set([quote, quote.replace("\\-", "-"), quote.replace(/\\(.)/gu, "$1")])) {
      for (let at = text.indexOf(spelling); at >= 0; at = text.indexOf(spelling, at + spelling.length)) {
        const rest = text.slice(at + spelling.length);
        const [, after, comment] = /^([^\n]*)(?:\n\n([^\n]+))?/u.exec(rest);
        const line = quote + after;
        const pair = line + "\n\n" + (comment || "");
        const match = (wanted.get(pair) || wanted.get(line))?.pop();
        if (match) {
          missing.delete(match);
          continue;
        }
        // An edited citation or comment may stand for any of these rows.
        // Only a citation of a different reference rules them all out.
        const citation = after.trimStart().replace(/^\[\[/u, "[");
        const sources = citationSpan(citation, 0)?.keys ?? [keyAt(citation, 0)?.key];
        if (!sources[0] || !key || sources.includes(key)) uncertain.add(quote);
      }
    }
  }
  const skipped = new Set();
  for (const mark of missing) {
    if (!uncertain.has(mark.quote)) continue;
    skipped.add(mark.quote);
    missing.delete(mark);
  }
  return { insert: [...missing], skipped };
}

class HighlightModal extends SuggestModal {
  constructor(plugin, editor, target, item, rows) {
    super(plugin.app);
    Object.assign(this, { plugin, editor, target, item, rows });
    this.picked = new Set();
    this.every = {};
    this.setPlaceholder(word("pickHighlights"));
    this.modalEl?.addClass?.("ibis-picker");
    this.scope.register(["Shift"], "Enter", event => {
      if (compositionKey(event)) return true;
      event.preventDefault();
      const row = selectedRow(this);
      if (row?.quote && !event.repeat) {
        if (this.picked.has(row)) this.picked.delete(row);
        else this.picked.add(row);
        for (const shown of [row, this.every]) if (shown.element) this.renderSuggestion(shown, shown.element);
      }
      return false;
    });
  }

  getSuggestions(query) {
    const rows = this.rows.filter(row => row.text.toLowerCase().includes(query.toLowerCase()));
    // Someone who typed is after particular highlights, never all of them.
    return query.trim() ? rows : [this.every, ...rows];
  }

  renderSuggestion(row, el) {
    row.element = el;
    if (!row.quote) return el.setText(word(this.picked.size ? "pickedHighlights" : "allHighlights"));
    const page = row.page ? word("quotePage", { page: row.page }) : "";
    el.setText([this.picked.has(row) && "✓", page, row.text].filter(Boolean).join(" · "));
  }

  async onChooseSuggestion(row) {
    const { target, item, editor, plugin } = this;
    try {
      target.check();
      const all = !row.quote && !this.picked.size;
      const seen = new Set();
      const highlights = [];
      for (const mark of this.rows) {
        if (all) {
          // All rows in this picker belong to the same reference.
          const identity = JSON.stringify([mark.quote, mark.page, mark.comment]);
          if (seen.has(identity)) continue;
          seen.add(identity);
        } else if (mark !== row && !this.picked.has(mark)) continue;
        const locator = mark.page ? { term: "page", value: mark.page } : undefined;
        const citation = await cite(plugin, [{ ...item, locator }], lost => new Notice(lost));
        const block = `${mark.quote} ${citation}` + (mark.comment ? `\n\n${literalText(mark.comment)}` : "");
        highlights.push({ block, page: mark.page, quote: mark.quote, citation });
      }
      const { insert, skipped } = all ? missingHighlights(target.text, highlights, item.key) : { insert: highlights };
      target.check();
      if (skipped?.size) new Notice([...skipped, word("pickHighlights")].join("\n"));
      if (!insert.length) {
        if (!skipped?.size) new Notice(word("alreadyInserted"));
        return;
      }
      // A cursor on the source key must never split the citation.
      const lines = target.text.split("\n");
      const to = { ...target.to };
      if (citationEnd(lines[to.line], to.ch) !== null) to.ch = lines[to.line].length;
      const before = to.ch || to.line ? "\n\n" : "";
      const next = to.ch < lines[to.line].length || lines[to.line + 1];
      const after = next ? "\n\n" : "";
      editor.replaceRange(before + insert.map(mark => mark.block).join("\n\n") + after, to);
      let offset = before.length;
      plugin.glow?.(editor, to, insert.map(mark => {
        const start = offset + mark.quote.length + 1;
        offset += mark.block.length + 2;
        return [start, mark.citation];
      }));
      if (insert.some(mark => !mark.page)) new Notice(word("highlightNoPage"));
    } catch (error) {
      new Notice(error.message);
    }
  }
}

class QuoteModal extends SuggestModal {
  constructor(plugin, editor, target, item, attachment) {
    super(plugin.app);
    this.plugin = plugin;
    this.editor = editor;
    this.target = target;
    this.item = item;
    this.attachment = attachment;
    this.asked = 0;
    this.setPlaceholder(word("quotePlaceholder", { key: item.key || item.title }));
    this.emptyStateText = word("quoteTypeWords");
    this.modalEl?.addClass?.("ibis-picker");
  }

  async getSuggestions(query) {
    const asked = ++this.asked;
    if (query.trim().length < 3) {
      this.emptyStateText = word("quoteTypeWords");
      return [];
    }
    await new Promise((resolve) => window.setTimeout(resolve, PAUSE_MS));
    if (asked !== this.asked) return [];
    try {
      const answer = await this.plugin.engine.call("find", { attachment: this.attachment, query });
      if (asked !== this.asked) return [];
      this.emptyStateText = NO_MATCHES;
      return answer.passages;
    } catch (error) {
      if (asked === this.asked) this.emptyStateText = error.message;
      return [];
    }
  }

  renderSuggestion(passage, el) {
    el.addClass?.("ibis-row");
    const main = el.createDiv({ cls: "ibis-row-main" });
    main.createDiv({ cls: "ibis-row-title", text: passage.quote });
    main.createDiv({ cls: "ibis-row-meta ibis-quote-context", text: passage.text });
    const page = passage.cite_page ? word("quotePage", { page: passage.cite_page }) : passage.pdf_page ? word("quotePdfPage", { page: passage.pdf_page }) : "";
    if (page) el.createDiv({ cls: "ibis-row-side" }).createSpan({ cls: "ibis-badge", text: page });
  }

  async onChooseSuggestion(passage) {
    try {
      const request = { attachment: this.attachment, quote: passage.quote, expected_cite: this.item.fingerprint || null };
      if (passage.pdf_page) request.pdf_page = passage.pdf_page;
      const quoted = await this.plugin.engine.call("quote", request);
      const page = quoted.cite_page;
      const citation = await cite(this.plugin, [{ ...this.item, locator: page ? { term: "page", value: page } : undefined }], (lost) => new Notice(lost));
      let text = `${quotedWords(quoted.quote)} ${citation}`;
      this.target.check();
      const to = { ...this.target.to };
      // A cursor on the source key must never split the citation.
      const end = citationEnd(this.target.text.split("\n")[to.line], to.ch);
      if (end !== null) {
        to.ch = end;
        text = ` ${text}`;
      }
      this.editor.replaceRange(text, to);
      this.editor.setCursor?.({ line: to.line, ch: to.ch + text.length });
      this.plugin.glow?.(this.editor, to, [[text.length - citation.length, citation]]);
      if (!page) new Notice(word("quotePageUnknown"));
    } catch (error) {
      new Notice(error.message);
    }
  }
}

/** Searches every style Ibis carries, the curated ones first; `chosen` takes the one picked. */
