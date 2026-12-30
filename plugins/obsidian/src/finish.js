// SPDX-License-Identifier: MIT
class StyleModal extends SuggestModal {
  /** `fallback`, when given, is offered first: going back to the default style. */
  constructor(plugin, current, chosen, fallback = null) {
    super(plugin.app);
    this.plugin = plugin;
    this.current = current;
    this.chosen = chosen;
    this.fallback = fallback;
    this.asked = 0;
    this.setPlaceholder(word("stylePlaceholder"));
    this.emptyStateText = NO_MATCHES;
  }

  async getSuggestions(query) {
    const asked = ++this.asked;
    const words = query.trim();
    if (words) await new Promise((resolve) => window.setTimeout(resolve, PAUSE_MS));
    if (asked !== this.asked) return [];
    try {
      const answer = await this.plugin.engine.call("styles", words ? { query: words, limit: 60 } : { limit: 60 });
      if (asked !== this.asked) return [];
      const styles = words ? answer.styles : answer.styles.filter((one) => one.curated);
      return [...(this.fallback && !words ? [{ fallback: true, id: this.fallback }] : []), ...styles];
    } catch (error) {
      if (asked === this.asked) this.emptyStateText = error.message === NOT_INSTALLED ? NOT_INSTALLED : word("failed", { reason: error.message });
      return [];
    }
  }

  renderSuggestion(one, el) {
    el.addClass?.("ibis-row");
    const main = el.createDiv({ cls: "ibis-row-main" });
    main.createDiv({ cls: "ibis-row-title", text: one.fallback ? word("styleDefault", { style: one.id }) : one.title });
    if (!one.fallback) main.createDiv({ cls: "ibis-row-meta", text: one.id });
    if (one.id === this.current && !one.fallback) el.createDiv({ cls: "ibis-row-side" }).createSpan({ cls: "ibis-badge", text: word("inUse") });
  }

  onChooseSuggestion(one) {
    return this.chosen(one.fallback ? null : one);
  }
}

/** Chooses the style one note cites in, kept in its `csl` property as Pandoc reads it. */
function chooseNoteStyle(plugin, file, text) {
  const own = styleName(frontOf(text)?.csl);
  const fallback = own ? vaultStyle(plugin) : null;
  new StyleModal(plugin, noteStyle(plugin, file.path, text).style, async (one) => {
    try {
      await plugin.app.fileManager.processFrontMatter(file, (front) => {
        if (one) front.csl = one.id;
        else delete front.csl;
      });
      new Notice(word("styleSet", { style: one ? one.title : fallback }));
    } catch (error) {
      new Notice(error.message);
    }
  }, fallback).open();
}

/**
 * A note as a finished document reads it: each citation in the note's style,
 * a note style's as Markdown footnotes, and the reference list where a live
 * list stands or else at the end. Front matter is left out, and a citation no
 * library has stays as written.
 */
async function finished(plugin, text, path) {
  return (await finish(plugin, text, path)).text;
}

/** The finished document, and the style it is written in. */
async function finish(plugin, text, path, view) {
  // The library can change without an edit to the note or its style.
  plugin.written.clear();
  const found = await written(plugin, text, path);
  if (view) {
    const issues = found.citations.filter(one => !one.runs || !one.source);
    if (issues.length) {
      new UnformattedModal(plugin.app, view, text, issues).open();
      return null;
    }
  }
  const lines = text.split("\n");
  const notes = [];
  // From the last citation back, so each earlier one stays where Ibis read it.
  for (const one of [...found.citations].reverse()) {
    if (!one.runs || !one.cited.end || one.cited.end.line !== one.cited.place.line) continue;
    const index = one.cited.place.line - 1;
    const line = lines[index];
    let from = unitsBefore(line, one.cited.place.column);
    const to = unitsBefore(line, one.cited.end.column);
    // A raised number or a note's mark sits against the word before it.
    const before = line.slice(0, from);
    // In a footnote of the note's own, a citation is part of its text.
    const within = /^\[\^[^\]]+\]:/u.test(line) || before.lastIndexOf("^[") > before.lastIndexOf("]");
    const mark = one.note && !within;
    if ((mark || (!one.note && raised(one))) && before.endsWith(" ")) from -= 1;
    // Footnotes the note has already keep their labels.
    const label = text.includes("[^") ? `ibis-${one.note}` : one.note;
    const note = markdown(one.runs);
    // A note's own full stop ends its sentence only where nothing follows.
    const put = mark ? `[^${label}]` : one.note && line.slice(to).trim() ? note.replace(/\.$/u, "") : note;
    if (mark) notes.unshift(`[^${label}]: ${note}`);
    lines[index] = line.slice(0, from) + put + line.slice(to);
  }
  let body = lines.join("\n").replace(/^---\r?\n[\s\S]*?\r?\n(?:---|\.\.\.)[ \t]*(?:\r?\n|$)/, "");
  const listed = ({ entries }) => entries.map((entry) => markdown(entryRuns(entry))).join("\n\n");
  const list = listed(found);
  const block = new RegExp("^```" + BLOCK + "[^\\n]*\\n([\\s\\S]*?)^```[ \\t]*$", "gm");
  const blocks = [...body.matchAll(block)];
  if (blocks.length) {
    const lists = [];
    for (const [, source] of blocks) {
      // A list with its own notes, style or language reads as it does in the note.
      const options = blockOptions(source);
      const read = options.from.length ? await blockText(plugin, options, path) : { text };
      const own = options.from.length || options.style || options.locale;
      lists.push(own ? listed(await written(plugin, read.text, path, false, options)) : list);
    }
    body = body.replace(block, () => lists.shift());
  } else if (list) body = `${body.trimEnd()}\n\n## ${noteWord("referencesHeading")}\n\n${list}`;
  if (notes.length) body = `${body.trimEnd()}\n\n${notes.join("\n")}`;
  return { text: `${body.trim()}\n`, style: found.style };
}

class UnformattedModal extends SuggestModal {
  constructor(app, view, text, issues) {
    super(app);
    this.view = view;
    this.text = text;
    this.issues = issues;
    this.setPlaceholder(word("unformatted"));
  }

  getSuggestions() { return this.issues; }

  renderSuggestion(one, el) {
    el.setText(`${one.cited.place.line} · ${one.source || one.cited.cites.map(c => "@" + c.key).join(", ")}`);
  }

  onChooseSuggestion(one) {
    const { editor } = this.view;
    if (editor.getValue() !== this.text) return new Notice(word("noteChanged"));
    const line = one.cited.place.line - 1;
    const pos = { line, ch: unitsBefore(editor.getLine(line), one.cited.place.column) };
    editor.setCursor(pos);
    editor.scrollIntoView({ from: pos, to: pos }, true);
    this.app.workspace.setActiveLeaf(this.view.leaf, { focus: true });
  }
}

/** Copies the note as `finished` writes it: Markdown, and the same drawn as rich text. */
async function copyFinished(plugin, view) {
  const path = view.file?.path;
  const text = view.editor.getValue();
  let done, style;
  try {
    const result = await finish(plugin, text, path, view);
    if (!result) return;
    ({ text: done, style } = result);
  } catch (error) {
    return new Notice(error.message);
  }
  let html = null;
  const holder = new Component();
  try {
    holder.load();
    const el = createDiv();
    await MarkdownRenderer.render(plugin.app, done, el, path || "", holder);
    html = el.innerHTML;
  } catch {
    // Markdown alone still pastes anywhere.
  } finally {
    holder.unload();
  }
  try {
    if (html && window.ClipboardItem) {
      await navigator.clipboard.write([new ClipboardItem({ "text/plain": new Blob([done], { type: "text/plain" }), "text/html": new Blob([html], { type: "text/html" }) })]);
    } else {
      await navigator.clipboard.writeText(done);
    }
  } catch {
    await navigator.clipboard.writeText(done);
  }
  // Named as the person chose it, "IEEE" and not "ieee".
  const named = await plugin.engine.call("styles", { query: style, limit: 60 }).catch(() => null);
  new Notice(word("noteCopied", { style: named?.styles.find((one) => one.id === style)?.title || style }));
}

/** The libraries this vault searches and where a new reference goes, as Settings says it. */
function librariesInUse(plugin) {
  const { libraries, adds_to: target } = plugin.choices;
  const names = new Intl.ListFormat(LANGUAGES[require("obsidian").getLanguage?.()] ?? "en-US").format(libraries);
  const where = destination(plugin);
  const adds = where?.kind === "bibtex" ? where.path.split(/[\\/]/).pop().replace(/\.bib(tex)?$/i, "") : where?.kind === "zotero" ? "Zotero" : target;
  return [libraries.length ? word("searchingNames", { libraries: names }) : NO_LIBRARY_CHOSEN, adds && word("addsTo", { library: adds })].filter(Boolean).join(" ");
}
