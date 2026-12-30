// SPDX-License-Identifier: MIT
/** Authors and year, as a list row shows them: "Vale and Oro, 2026". */
function byline(csl, translate = word) {
  const names = (csl.author || csl.editor || []).map((name) => name.family || name.literal).filter(Boolean);
  const year = csl.issued && csl.issued["date-parts"] && csl.issued["date-parts"][0] && csl.issued["date-parts"][0][0];
  const authors = names.length > 2 ? translate("bylineOthers", { first: names[0] })
    : names.length === 2 ? translate("bylinePair", { first: names[0], second: names[1] }) : names[0];
  return [authors, year].filter(Boolean).join(", ");
}

/**
 * A record as Ibis answers it, with its title as Ibis shows it: a title can
 * hold formatting marks (`<i>`, a protected capital), and the plugin shows text.
 */
function plain(item, title) {
  const data = item.object.data;
  if (title) data.csl = { ...data.csl, title };
  return data;
}

/** One search hit as the modal shows it, with what Ibis read off the query's ends. */
function reference(hit, shorthand) {
  const data = plain(hit.item, hit.title);
  const csl = data.csl || {};
  return {
    id: data.id,
    fingerprint: hit.item.fingerprints?.cite,
    key: data.citation_keys && data.citation_keys[0] ? data.citation_keys[0].value : null,
    title: csl.title || word("untitled"),
    details: byline(csl),
    container: csl["container-title"] || csl.publisher || "",
    locator: shorthand?.locator?.locator || null,
    typed: shorthand?.locator?.typed || "",
    prefix: shorthand?.prefix || "",
  };
}


/**
 * The citation from the running Ibis, in the format chosen there for Obsidian
 * at this moment. Empty unless every reference is in it.
 */
async function rendered(plugin, items, lost) {
  const { cites_as: output } = await plugin.engine.call("choices", { app: APP_ID });
  if (!output) return "";
  const citation = await plugin.engine.call("cite", { items, output });
  // A library file that no longer reads, or a reference that changed: the command line says so.
  if (citation.source_health.status !== "ok" || citation.outcomes.length !== items.length || citation.outcomes.some(({ outcome }) => outcome !== "rendered")) return "";
  if (citation.losses.some(({ reason }) => reason === "unsupported")) lost(word("leftOut"));
  return citation.text.trim();
}

/**
 * The citation for the chosen references, in order, in Obsidian's format.
 * `lost` hears what that format cannot show, such as a page in a wiki link.
 */
async function cite(plugin, picks, lost = () => {}) {
  const items = picks.map((pick) => {
    const item = { item: pick.id, expected_cite: pick.fingerprint };
    if (pick.locator) item.locator = pick.locator;
    if (pick.prefix) item.prefix = [{ text: pick.prefix }];
    if (pick.suffix) item.suffix = [{ text: pick.suffix }];
    if (pick.suppress) item.suppress_author = true;
    if (pick.narrative) item.form = "narrative";
    return item;
  });
  let text = await rendered(plugin, items, lost).catch(() => "");
  if (!text) {
    // A project chosen for Obsidian also gets the reference in its file, and a citation Ibis refused gets its reason in words.
    const { stdout, stderr } = await run(plugin, ["cite", "--request", "--for-app", APP_ID, ...libraries(plugin)], JSON.stringify({ items }));
    text = stdout.trim();
    if (!text) throw new Error(firstLine(stderr) ? word("failed", { reason: firstLine(stderr) }) : word("noCitation"));
    // The command line's English for a loss: `cli-loss-left-out` in the catalogue.
    if (/ can’t show .+ left out\.$/mu.test(stderr)) lost(word("leftOut"));
  }
  // Words around a citation are the note's own Markdown: *see* stays as typed.
  return text.replace(/\\([*_])((?:(?!\\\1)[^\n])+)\\\1/gu, "$1$2$1");
}

/** Where a character column (from 1) falls in a line, as the editor counts. */
function unitsBefore(line, column) {
  return [...line].slice(0, column - 1).join("").length;
}

/**
 * The citations of some Markdown as Ibis reads them, never in code or
 * comments, each with its range and its references. Null when Ibis could not
 * read the text.
 */
async function citationsIn(plugin, text) {
  try {
    const answer = await plugin.engine.call("check", { text, kind: "markdown", cited: true });
    return answer.outcome === "checked" ? answer.cited || [] : null;
  } catch (error) {
    if (error.data?.code === "bad-input") throw new Error(UPDATE_IBIS);
    throw error;
  }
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
  const cited = await citationsIn(plugin, text);
  if (!cited) throw new Error(word("paragraphUnreadable"));
  const line = lines[cursor.line];
  const column = [...line.slice(0, cursor.ch)].length + 1;
  const found = cited.find(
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
    if (!shown) throw new Error(word("notInLibrariesToEdit", { key: `@${one.key}` }));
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

// The user can move the selection or switch notes while the engine works.
function noteTarget(plugin, editor, view) {
  const viewed = view?.file;
  const buffer = editor.cm?.state.doc;
  const active = plugin.app.workspace.getActiveViewOfType?.(MarkdownView);
  const file = plugin.app.workspace.getActiveFile?.();
  const text = editor.getValue();
  const from = { ...editor.getCursor("from") }, to = { ...editor.getCursor("to") };
  function moved(side, saved) {
    const cursor = editor.getCursor(side);
    return cursor.line !== saved.line || cursor.ch !== saved.ch;
  }
  function check() {
    if (view?.file !== viewed || file !== plugin.app.workspace.getActiveFile?.()
        || active !== plugin.app.workspace.getActiveViewOfType?.(MarkdownView)
        || (buffer && buffer !== editor.cm?.state.doc)
        || moved("from", from) || moved("to", to) || editor.getValue() !== text) {
      throw new Error(word("noteChanged"));
    }
  }
  return { from, to, text, check };
}

/**
 * Opens the picker on the citation at the cursor, to change it in place, with
 * the details of `key` open when it is given.
 */
async function editCitation(plugin, editor, view, key = null) {
  try {
    const target = noteTarget(plugin, editor, view);
    const lines = target.text.split("\n");
    const found = await citationAt(plugin, lines, target.from);
    if (!found) return new Notice(word("putCursor"));
    const picks = await picksOf(plugin, found);
    target.check();
    // The pane can add a work only once. Never open a partial citation.
    if (picks.some((item, i) => picks.findIndex(other => sameItem(item.id, other.id)) !== i)) {
      return new Notice(word("repeatedWork"));
    }
    const original = lines[found.from.line].slice(found.from.ch, found.to.ch);
    new CitationWindow(plugin, editor, view, { ...target, original, from: found.from, to: found.to }, picks, key).open();
  } catch (error) {
    new Notice(error.message);
  }
}

/**
 * The `[cite: Rivera, marsh maps]` marks of a note, left to fill in later. Code
 * and `\[cite: x]` stay as they are, and one with a key is a citation already.
 */
function openMarks(editor) {
  const marks = [];
  editor.getValue().split("\n").forEach((text, line) => {
    for (const found of text.matchAll(/(?<!\\)\[cite:([^[\]@]*)\]/gi)) {
      const from = { line, ch: found.index };
      if (inCode(editor, from, text.slice(0, found.index))) continue;
      marks.push({ from, to: { line, ch: found.index + found[0].length }, words: found[1].trim() });
    }
  });
  return marks;
}

/** Opens the picker on a mark, searching for its words, to put the citation in its place. */
function fillMark(plugin, editor, view, mark) {
  editor.setCursor(mark.from);
  editor.scrollIntoView?.({ from: mark.from, to: mark.to }, true);
  const target = { ...noteTarget(plugin, editor, view), from: mark.from, to: mark.to, mark: mark.words };
  new CitationWindow(plugin, editor, view, target).open();
}

/** Fills the next mark from the cursor on, then those above it. */
function fillNextMark(plugin, editor, view) {
  const marks = openMarks(editor);
  if (!marks.length) return new Notice(word("noMarks"));
  const { line, ch } = editor.getCursor("from");
  const next = marks.find(({ from }) => from.line > line || (from.line === line && from.ch >= ch));
  fillMark(plugin, editor, view, next || marks[0]);
}

/** The reference notes' link for a citation key, as Obsidian resolves it by name. */
function noteLink(plugin, key) {
  const made = existingNote(plugin, key);
  return `[[${made ? made.basename : noteName(key)}]]`;
}
