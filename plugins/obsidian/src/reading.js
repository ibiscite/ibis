// SPDX-License-Identifier: MIT
/** Fills `el` with what a record says, as text: never the library's markup. */
function card(el, key, record, problem = word("missing")) {
  if (!record) {
    el.createEl("div", { text: `@${key}` });
    el.createEl("small", { text: problem });
    return;
  }
  const csl = record.csl || {};
  el.createEl("div", { cls: "ibis-title", text: csl.title || word("untitled") });
  const where = [csl["container-title"] || csl.publisher, csl.DOI ? `doi:${csl.DOI}` : null].filter(Boolean).join(" · ");
  el.createEl("small", { text: [byline(csl), where].filter(Boolean).join(" · ") });
}

/**
 * What a note cites, as the note is shown and counted: each reference once,
 * in the order first cited, with the lines that cite it, and its reference
 * list, each entry with the row it is. A key that names no one reference is
 * `not-found` or `ambiguous`, with no record.
 */
async function cited(plugin, text, path) {
  const found = await written(plugin, text, path);
  const rows = new Map();
  const row = (name, status, line) => {
    if (!rows.has(name)) rows.set(name, { key: name, status, lines: [], record: null });
    const { lines } = rows.get(name);
    if (!lines.includes(line)) lines.push(line);
  };
  for (const one of found.citations) {
    for (const { key, locator } of one.cited.cites) {
      row(key, one.missing.includes(key) ? "not-found" : one.ambiguous.includes(key) ? "ambiguous" : "found", one.cited.place.line);
      if (locator?.term === "page") rows.get(key).locator ??= locator;
    }
  }
  for (const one of rows.values()) if (one.status === "found") one.record = await lookUp(plugin, one.key);
  const entries = found.entries.filter((entry) => rows.get(entry.key)?.record).map((entry) => ({ row: rows.get(entry.key), runs: entryRuns(entry) }));
  return { rows: [...rows.values()], entries, help: found.help, complete: found.complete };
}

/** A reference list entry's runs: its number or label, then its text. */
function entryRuns(entry) {
  return [...(entry.margin || []), ...(entry.margin?.length ? [{ text: " " }] : []), ...entry.content];
}

/**
 * One entry's runs as Markdown: `*italic*`, `**bold**` and `<sup>` or `<sub>`,
 * the rest escaped.
 */
function markdown(runs) {
  return runs
    .map((run) => {
      let text = run.text.replace(/([\\`*_[\]<>#|$]|~(?=~)|=(?==)|%(?=%))/g, "\\$1");
      const tag = SCRIPT_TAGS[run.script];
      if (tag && text.trim()) text = `<${tag}>${text}</${tag}>`;
      const mark = (run.bold ? "**" : "") + (run.italic ? "*" : "");
      if (!mark || !text.trim()) return text;
      // Markdown emphasis cannot start or end with a space, so the spaces stay outside.
      const [, lead, middle, trail] = /^(\s*)([\s\S]*?)(\s*)$/.exec(text);
      return `${lead}${mark}${middle}${[...mark].reverse().join("")}${trail}`;
    })
    .join("")
    .trim();
}

/** The element for a raised or lowered run, as Nature's citation numbers are. */
const SCRIPT_TAGS = { superscript: "sup", subscript: "sub" };

/** Whether a citation shows as a raised number: a note's mark, or Nature's. */
function raised(one) {
  return !!one.note || one.runs?.[0]?.script === "superscript";
}

/** Writes an entry's runs into `el` as text, never as markup. */
function runsInto(el, runs) {
  for (const run of runs) {
    let target = el;
    if (SCRIPT_TAGS[run.script]) target = target.createEl(SCRIPT_TAGS[run.script]);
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

/** Opens the paper in Ibis, at the page typed for it. */
async function openPaper(plugin, item) {
  if (!item?.key) return;
  const file = plugin.fileOf?.[item.id?.library];
  const page = item.locator?.term === "page" ? ["--page", item.locator.value] : [];
  try {
    await run(plugin, ["preview", item.key, ...page, ...(file ? ["--file", file] : [])]);
  } catch (error) {
    new Notice(error.message);
  }
}

/** Opens the reference's PDF in Zotero, or selects the reference when it has none. */
async function openInZotero(plugin, { id, key, locator }) {
  const pdf = locator?.term === "page" ? { kind: "printed", printed: locator.value } : { kind: "pdf" };
  for (const target of [pdf, { kind: "reveal" }]) {
    try {
      const answer = await plugin.engine.call("zotero-link", { item: { by: "id", value: id }, target });
      window.open(answer.uri);
      return;
    } catch {
      // No PDF: show the reference instead.
    }
  }
  new Notice(word("zoteroFailed", { key: `@${key}` }));
}

async function openReference(plugin, editor) {
  try {
    const target = noteTarget(plugin, editor);
    const lines = target.text.split("\n");
    const found = await citationAt(plugin, lines, target.from);
    const key = keyAt(lines[target.from.line], target.from.ch)?.key;
    const cite = found?.cites.find(one => one.key === key) || (found?.cites.length === 1 && found.cites[0]);
    if (!cite) return new Notice(word("chooseKey"));
    const zotero = await zoteroLibraries(plugin);
    const open = item => (zotero.has(item.id.library) ? openInZotero : openPaper)(plugin, { ...item, locator: cite.locator });
    const shown = await lookUp(plugin, cite.key, true, open);
    target.check();
    if (shown === null) return new Notice(word("notInLibraries", { key: `@${cite.key}` }));
    if (shown) return open(reference({ item: shown }));
  } catch (error) {
    new Notice(error.message);
  }
}

/**
 * The style and language a note asks for in its own properties, as Pandoc
 * reads them (`csl: chicago-author-date.csl`, `lang: en-GB`), or the vault's
 * style and the language chosen in Ibis. A `csl` path names the style by its
 * file's name.
 */
function noteStyle(plugin, path, text = null) {
  const file = path && plugin.app.vault.getAbstractFileByPath(path);
  // The text being written knows its properties before Obsidian's cache does.
  const front = frontOf(text) || (file && plugin.app.metadataCache.getFileCache(file)?.frontmatter) || {};
  return { style: styleName(front.csl) || vaultStyle(plugin), locale: localeName(front.lang) || plugin.choices?.locale || null };
}

/** The `csl` and `lang` a note's text names in its front matter, or null without one. */
function frontOf(text) {
  const block = typeof text === "string" && /^---\r?\n([\s\S]*?)\r?\n(?:---|\.\.\.)\s*(?:\r?\n|$)/.exec(text);
  if (!block) return null;
  const front = {};
  for (const key of ["csl", "lang"]) {
    const line = new RegExp(`^${key}:[ \\t]*(.*?)[ \\t]*$`, "m").exec(block[1]);
    if (line) front[key] = line[1].replace(/^(["'])(.*)\1$/, "$2");
  }
  return front;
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
async function written(plugin, text, path, chosen = false, want = null) {
  if (!DESKTOP) return shownFrom(plugin, text, shownAs(path, want));
  // The style can be Ibis's own, known once it runs.
  if (!plugin.choices) await plugin.engine.start();
  const own = noteStyle(plugin, path, text);
  const asked = { style: want?.style || own.style, locale: want?.locale || own.locale };
  const { style, locale } = chosen ? { style: vaultStyle(plugin), locale: null } : asked;
  if (path && plugin.styles && !plugin.styles.has(path)) plugin.styles.set(path, `${own.style}\u0000${own.locale || ""}`);
  const cacheKey = `${style}\u0000${locale || ""}\u0000${text}`;
  // What a phone or tablet shows for this note, or for this list in it.
  const shown = path?.endsWith(".md") ? shownAs(path, want) : null;
  const keep = (reading) => shown && reading.then((found) => keepShown(plugin, shown, found)).catch(() => {});
  const kept = plugin.written.get(cacheKey);
  if (kept) {
    // The same words in another note, such as a copy.
    if (!plugin.shown?.[shown]) keep(kept);
    return kept;
  }
  const request = { text, kind: "markdown", cited: true, style };
  if (locale) request.output_locale = locale;
  // A blank note cites nothing, and Ibis reads no blank text.
  const blank = { outcome: "checked", complete: true, written: { citations: [] } };
  const answer = (text.trim() ? plugin.engine.call("check", request) : Promise.resolve(blank)).then((checked) => {
    if (checked.outcome !== "checked" || !checked.written) throw new Error(UPDATE_IBIS);
    const lines = text.split("\n");
    const notes = !!checked.written.notes;
    let note = 0;
    const citations = (checked.cited || []).map((cited, index) => {
      const runs = checked.written.citations[index] || null;
      const here = (checked.findings || []).filter((finding) => finding.key && samePlace(finding.place, cited.place));
      const missing = here.filter((finding) => !["renamed", "ambiguous", "duplicate", "quote-without-locator"].includes(finding.problem)).map((finding) => finding.key);
      const ambiguous = here.filter((finding) => finding.problem === "ambiguous").map((finding) => finding.key);
      const one = { cited, runs, note: runs && notes ? ++note : 0, source: null, missing, ambiguous };
      if (cited.end && cited.end.line === cited.place.line) {
        one.source = [...lines[cited.place.line - 1]].slice(cited.place.column - 1, cited.end.column - 1).join("");
      }
      return one;
    });
    // For a key no library holds: the keys a letter or two away and the references its words name.
    const help = {};
    for (const finding of checked.findings || []) if (finding.problem === "missing" && finding.key && finding.help) help[finding.key] = finding.help;
    return { style, citations, notes, entries: checked.written.entries || [], help, complete: checked.complete };
  });
  // A style or language the note names that Ibis does not have: the chosen style.
  const named = !chosen && (asked.style !== vaultStyle(plugin) || asked.locale);
  const result = named ? answer.catch((error) => (error.message === UPDATE_IBIS ? Promise.reject(error) : written(plugin, text, path, true))) : answer;
  plugin.written.set(cacheKey, result);
  result.catch(() => plugin.written.delete(cacheKey));
  keep(result);
  // Only the newest few texts are kept: the open notes as they read now.
  while (plugin.written.size > 8) plugin.written.delete(plugin.written.keys().next().value);
  return result;
}

/** How many notes' citations data.json keeps for phones and tablets, the latest read first. */
const SHOWN_NOTES = 200;

/** What a reading is kept under: its note's path, and for a list with options of its own those too. */
function shownAs(path, want) {
  const own = want && (want.style || want.locale || want.from.length);
  return own ? [path, want.style, want.locale || "", ...want.from].join("\n") : path;
}

/** The readings kept for a note follow its name, and go when it goes. */
function moveShown(plugin, old, path) {
  let moved = false;
  for (const [name, kept] of Object.entries(plugin.shown || {})) {
    if (name !== old && !name.startsWith(`${old}\n`)) continue;
    delete plugin.shown[name];
    if (path) plugin.shown[path + name.slice(old.length)] = kept;
    moved = true;
  }
  if (moved) plugin.saveShown();
}

/** Keeps a note's citations as its style prints them, for a phone or tablet to show. */
function keepShown(plugin, path, found) {
  if (!plugin.shown) return;
  const kept = {
    notes: found.notes,
    citations: found.citations.filter((one) => one.source).map(({ source, runs, note, missing }) => ({ source, runs, note, missing })),
    entries: found.entries.map(({ key, margin, content }) => ({ key, margin, content })),
  };
  const now = JSON.stringify(kept);
  if (JSON.stringify(plugin.shown[path]) === now) return;
  const nothing = !kept.citations.length && !kept.entries.length;
  if (nothing && !plugin.shown[path]) return;
  delete plugin.shown[path];
  if (nothing) return plugin.saveShown();
  plugin.shown[path] = kept;
  const paths = Object.keys(plugin.shown);
  for (const old of paths.slice(0, Math.max(0, paths.length - SHOWN_NOTES))) delete plugin.shown[old];
  plugin.saveShown();
}

/**
 * On a phone or tablet: a note's citations as a computer last read them,
 * found again in the text by what they were written as, in order. A citation
 * written since then shows as written.
 */
function shownFrom(plugin, text, path) {
  const kept = plugin.shown?.[path];
  if (!kept) return { citations: [], notes: false, entries: [], help: {} };
  const lines = text.split("\n");
  let line = 0;
  let at = 0;
  const citations = [];
  for (const one of kept.citations) {
    let found = -1;
    let row = line;
    for (; row < lines.length; row++) {
      found = lines[row].indexOf(one.source, row === line ? at : 0);
      if (found >= 0) break;
    }
    if (found < 0) continue;
    line = row;
    at = found + one.source.length;
    const column = [...lines[row].slice(0, found)].length + 1;
    const place = { line: row + 1, column };
    citations.push({ ...one, cited: { place, end: { line: row + 1, column: column + [...one.source].length } } });
  }
  return { citations, notes: kept.notes, entries: kept.entries, help: {} };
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
        window.clearTimeout(this.waiting);
        this.waiting = window.setTimeout(() => this.render(), PAUSE_MS * 4);
      }),
    );
    this.render();
  }

  onunload() {
    window.clearTimeout(this.waiting);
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
    if (!DESKTOP && !this.plugin.shown[shownAs(this.path, this.options)]) notes.push(word("readOnComputer"));
    else if (!found.entries.length) notes.push(word(read.paths.length > 1 ? "notesCiteNothing" : "noteCitesNothing"));
    if (missing.size) notes.push(word("missingKeys", { keys: [...missing].map((key) => `@${key}`).join(", ") }));
    if (read.missing.length) notes.push(word("noNoteNamed", { links: read.missing.map((link) => `[[${link}]]`).join(", ") }));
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
  if (!DESKTOP || !keys.length || !HoverPopover) return;
  const parent = { hoverPopover: null };
  el.addEventListener("mouseover", () => {
    if (parent.hoverPopover) return;
    const popover = new HoverPopover(parent, el, 300);
    // A citation redrawn while hovered never gets its mouseleave: close the card.
    const watch = window.setInterval(() => {
      if (parent.hoverPopover !== popover) window.clearInterval(watch);
      else if (!el.isConnected) popover.hide();
    }, 500);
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
