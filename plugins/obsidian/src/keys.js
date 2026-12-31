// SPDX-License-Identifier: MIT
/**
 * The cursor is in code or front matter, where `@` starts no citation: inline
 * code on its line, a fenced block above it, or the note's opening `---` block.
 */
function inCode(editor, cursor, before) {
  if ((before.match(/`/g) || []).length % 2) return true;
  let fenced = false;
  let front = editor.getLine(0).trim() === "---" && cursor.line > 0;
  for (let line = front ? 1 : 0; line < cursor.line; line++) {
    const text = editor.getLine(line).trim();
    if (front) {
      if (text === "---" || text === "...") front = false;
    } else if (/^(```|~~~)/.test(text)) fenced = !fenced;
  }
  return front || fenced;
}

/**
 * Suggests references while you type `@` in a note, as Zettlr does: after a
 * space, `[`, `;` or `-`, never inside a word such as an email address. An
 * `@` alone offers the references cited lately.
 */
class KeySuggest extends EditorSuggest {
  constructor(plugin) {
    super(plugin.app);
    this.plugin = plugin;
    this.limit = 12;
    // Obsidian handles Enter alone.
    for (const modifier of ["Shift", "Mod", "Alt"]) {
      this.scope?.register?.([modifier], "Enter", (event) => {
        if (compositionKey(event)) return true;
        if (event.repeat) return false;
        this.pressed = modifier;
        this.suggestions?.useSelectedItem?.(event);
        this.pressed = null;
        return false;
      });
    }
    this.setInstructions?.([
      { command: "↵", purpose: word("keyInsert") },
      { command: "shift ↵", purpose: word("keyAdd") },
      { command: `${MOD} ↵`, purpose: word("keyOpen") },
      { command: `${ALT} ↵`, purpose: word("keyDifferently") },
    ]);
  }

  onTrigger(cursor, editor) {
    if (!this.plugin.settings.suggest || editor.cm?.composing) return null;
    const before = editor.getLine(cursor.line).slice(0, cursor.ch);
    const trigger = this.plugin.settings.trigger;
    const match = (trigger === "@@" ? /(^|[\s[;(-])@@([^\s@[\];,]*)$/u : /(^|[\s[;(-])@([^\s@[\];,]*)$/u).exec(before);
    if (!match || inCode(editor, cursor, before)) return null;
    // A key just chosen is not asked about again while the cursor stays after it.
    const chosen = this.chosen;
    if (chosen && chosen.line === cursor.line && chosen.ch === cursor.ch && chosen.text === before) return null;
    this.chosen = null;
    const at = match.index + match[1].length;
    // With [@, only a citation in square brackets starts suggestions.
    if (trigger === "[@" && !/\[[^\]]*$/u.test(before.slice(0, at))) return null;
    return { start: { line: cursor.line, ch: at }, end: cursor, query: match[2] };
  }

  getSuggestions(context) {
    // Obsidian closes the list on any empty answer, even one for words since
    // replaced, so every answer is the newest search's.
    const { editor, start, end } = context;
    const offered = this.offered = { editor, file: this.app.workspace.getActiveFile?.(),
      doc: editor.cm?.state.doc ?? editor.getValue?.() };
    const open = openCitation(editor.getLine(start.line), start.ch, end.ch);
    // A replaced answer waits for its replacement's, which may itself wait for a newer one.
    offered.answer = this.find(context, offered, open).then(items => {
      if (offered !== this.offered) return this.offered.answer;
      offered.items = items;
      return items;
    });
    return offered.answer;
  }

  async find({ query, editor }, offered, open) {
    try {
      if (!query) {
        const keys = keysIn(editor.getValue?.() || "").filter(key => !open?.keys.includes(key));
        const here = await Promise.all(keys.slice(0, this.limit).map(key => lookUp(this.plugin, key, true)));
        const recent = await recentRows(this.plugin).catch(() => []);
        return [...here.filter(Boolean).map(item => reference({item})),
          ...recent.filter(item => item.key && !keys.includes(item.key) && !open?.keys.includes(item.key))].slice(0, this.limit);
      }
      await new Promise((resolve) => window.setTimeout(resolve, PAUSE_MS));
      if (offered !== this.offered) return [];
      return (await this.plugin.api.v1.search(query, {limit:this.limit})).filter(item => item.key);
    } catch {
      return [];
    }
  }

  renderSuggestion(item, el) {
    el.addClass?.("ibis-row");
    el.addClass?.("ibis-suggest");
    const main = el.createDiv({ cls: "ibis-row-main" });
    main.createDiv({ cls: "ibis-row-title", text: item.title });
    main.createDiv({ cls: "ibis-row-meta", text: [item.details, item.container].filter(Boolean).join(" · ") });
    el.createDiv({ cls: "ibis-row-side" }).createSpan({ cls: "ibis-key", text: item.key });
  }

  /**
   * Enter writes the key where the trigger was typed. Shift+Enter puts it in
   * brackets with a trigger after it, which asks for the next reference.
   * Cmd+Enter opens the paper and writes nothing. Alt+Enter writes the key and
   * opens its details.
   */
  selectSuggestion(item, event) {
    const context = this.context;
    if (!context || !item.key || context.editor.cm?.composing || compositionKey(event) || event?.repeat) return;
    const { editor, start, file } = context;
    const offered = this.offered;
    const active = this.app.workspace.getActiveFile?.();
    if (this.used === context || (file && file !== active)) return;
    // Obsidian can leave the last list visible until a new query resolves.
    if (offered && (!offered.items?.includes(item) || offered.editor !== editor || offered.file !== active
        || offered.doc !== (editor.cm?.state.doc ?? editor.getValue?.()))) return;
    const cursor = editor.getCursor?.();
    if (offered && cursor && (cursor.line !== context.end.line || cursor.ch !== context.end.ch || editor.somethingSelected?.())) return;
    if (this.pressed === "Mod") return void openPaper(this.plugin, item);
    this.used = context;
    const adding = this.pressed === "Shift";
    const differently = this.pressed === "Alt";
    const end = { ...context.end };
    const key = `@${bracedKey(item.key)}`;
    let text = key;
    const open = openCitation(editor.getLine(start.line), start.ch, end.ch);
    if (adding) {
      // What the citation already holds after the cursor stays before the next one.
      text = `${open ? "" : "["}${text}${open?.rest || ""}; ${this.plugin.settings.trigger === "@@" ? "@@" : "@"}`;
      if (open?.closed) end.ch += open.rest.length + 1;
    }
    // Details are read from a whole citation, so one still open is closed.
    editor.replaceRange(adding || (differently && open && !open.closed) ? `${text}]` : text, start, end);
    const after = { line: start.line, ch: start.ch + text.length };
    editor.setCursor(after);
    this.chosen = adding ? null : { ...after, text: editor.getLine(after.line).slice(0, after.ch) };
    this.plugin.glow?.(editor, start, [[adding && !open ? 1 : 0, key]]);
    if (differently) editCitation(this.plugin, editor, this.plugin.app.workspace.getActiveViewOfType(MarkdownView), item.key);
  }
}

/**
 * The square brackets around `from` on this line, or null outside any: the
 * keys they hold, their text after `to`, and whether they close. A `[[` link
 * is not one.
 */
function openCitation(line, from, to) {
  const opening = /(?:^|[^[])\[([^[\]]*)$/u.exec(line.slice(0, from));
  if (!opening) return null;
  const closing = /^([^[\]]*)\]/u.exec(line.slice(to));
  const rest = closing ? closing[1] : "";
  const keys = [opening[1], rest].flatMap((text) => [...text.matchAll(/@/gu)].map(({ index }) => keyAt(text, index)?.key));
  return { keys, rest, closed: !!closing };
}

/**
 * The citation key written at character `at` of a line, as Pandoc writes one
 * after `@`: in braces, such as `@{o'brien2020}`, or with the trailing
 * punctuation a sentence adds left out. An `@` inside a word, as in an
 * address, starts no key.
 */
function keyAt(line, at) {
  // Leave trailing punctuation for the next key, as in \@literal-@dale.
  for (const match of line.matchAll(/(^|[^\p{L}\p{N}_@])@(?:\{([^{}\s]+)\}|([\p{L}\p{N}_](?:[\p{L}\p{N}_:.#$%&\-+?<>~/]*[\p{L}\p{N}_])?))/gu)) {
    const key = match[2] || match[3];
    const from = match.index + match[1].length;
    const to = from + (match[2] ? 3 : 1) + key.length;
    if (at >= from && at <= to && !escapedAt(line, from)) return { key, from, to };
  }
  return null;
}

// An odd number of backslashes makes the @ part of the person's words.
function escapedAt(line, at) {
  return /(?:^|[^\\])(?:\\\\)*\\$/u.test(line.slice(0, at));
}

// Ignore literal brackets inside a citation without moving the cursor offsets.
function citationBrackets(line) {
  return line.replace(/\\[\\[\]]/gu, pair => pair === "\\\\" ? pair : "  ");
}

/** `key` as Pandoc writes it after `@`: in braces when it would end early. */
function bracedKey(key) {
  const plain = /^[\p{L}\p{N}_](?:[\p{L}\p{N}_]|[:.#$%&\-+?<>~/](?=[\p{L}\p{N}_]))*$/u.test(key);
  return plain ? key : `{${key}}`;
}

/**
 * The cursor at `at` is in a citation: on a key such as `@vale2024`, or in
 * square brackets that hold one, such as `[see @vale2024, p. 4]`.
 */
function onCitation(line, at) {
  if (keyAt(line, at)) return true;
  const span = citationSpan(line, at);
  return !!span && at > span.from && at < span.to;
}

/**
 * Where the citation around the cursor at `at` ends: after its closing bracket,
 * the link it is in, or the page that follows its key. Null outside a citation.
 */
function citationEnd(line, at) {
  line = citationBrackets(line);
  for (const { 0: text, index } of line.matchAll(/\[+[^[\]]*@[^[\]]*\]+(?:\([^()]*\))?/gu)) {
    if (at > index && at < index + text.length && keysIn(text).length) return index + text.length;
  }
  for (const { index } of line.matchAll(/@/gu)) {
    const found = keyAt(line, index);
    if (!found || found.from !== index) continue;
    const page = /^ \[[^[\]]*\](?!\()/u.exec(line.slice(found.to))?.[0].length || 0;
    if (at > index && (at <= found.to || at < found.to + page)) return found.to + page;
  }
  return null;
}

/** The key being written: the cursor stands right after it, and it is nowhere else in the note. */
function keyBeingTyped(editor) {
  const at = editor?.hasFocus?.() && editor.getCursor("to");
  const found = at && keyAt(editor.getLine(at.line), at.ch);
  if (!found || found.to !== at.ch) return null;
  const others = editor.getValue().split("\n").flatMap((line) => [...line.matchAll(/@/gu)].filter(({ index }) => keyAt(line, index)?.key === found.key));
  return others.length === 1 ? found.key : null;
}

/** Opens the reference note of the key under the cursor, or the note picker. */
async function openNoteAtCursor(plugin) {
  const editor = plugin.app.workspace.getActiveViewOfType(MarkdownView)?.editor;
  const cursor = editor?.getCursor("from");
  const found = cursor && keyAt(editor.getLine(cursor.line), cursor.ch);
  if (!found) return new NoteModal(plugin).open();
  try {
    const record = await lookUp(plugin, found.key);
    if (!record) return new Notice(word("notInLibraries", { key: `@${found.key}` }));
    await openNote(plugin, found.key, record.csl);
  } catch (error) {
    new Notice(error.message);
  }
}

/**
 * The note with its properties blanked, line for line: a reference note's
 * `doi:` is a property, not a citation.
 */
function withoutProperties(text) {
  return text.replace(/^---\r?\n[\s\S]*?\r?\n---(?=\r?\n|$)/, (block) => block.replace(/[^\r\n]/g, ""));
}

/** The keys a note cites, in order, once each, as written. */
function keysIn(text) {
  const keys = [];
  for (const line of withoutProperties(text).split("\n")) {
    for (let at = line.indexOf("@"); at >= 0; at = line.indexOf("@", at + 1)) {
      const found = keyAt(line, at);
      if (found && found.from === at && !keys.includes(found.key)) keys.push(found.key);
    }
  }
  return keys;
}

/**
 * The bracketed citation that `at` is in or at either edge of, such as
 * `[see @vale2024, p. 4; @fen2023]`, with its keys.
 */
function citationSpan(line, at) {
  for (const match of citationBrackets(line).matchAll(/\[[^[\]]*@[^[\]]*\]/gu)) {
    const from = match.index;
    const to = from + match[0].length;
    if (at < from || at > to) continue;
    const keys = keysIn(match[0]);
    if (keys.length) return { from, to, keys };
  }
  return null;
}

/**
 * The keys a missing key likely meant, closest first: library keys a letter
 * or two away, then the one reference its words clearly name.
 */
function suggestedKeys(help) {
  if (!help) return [];
  const keys = [...(help.near_keys || [])];
  const named = help.decided && help.candidates?.[0]?.key;
  if (named && !keys.includes(named)) keys.push(named);
  return keys.slice(0, 3);
}

/**
 * Where the note cites `key`, as the editor counts it, from the key's start
 * to its end: only inside the citations Ibis reads, so a key in code, a
 * comment or the note's properties is left alone.
 */
async function keyPlaces(plugin, text, key) {
  const read = withoutProperties(text);
  const cited = await citationsIn(plugin, read);
  if (!cited) throw new Error(word("paragraphUnreadable"));
  const lines = read.split("\n");
  const places = [];
  for (const { place, end, cites } of cited) {
    if (!end || !cites.some((one) => one.key === key)) continue;
    for (let line = place.line; line <= end.line; line++) {
      // Code inside a citation, as in [see `@key` and @key], is not part of it.
      const written = lines[line - 1].replace(/(`+)[^`]+\1/g, (code) => " ".repeat(code.length));
      const first = line === place.line ? unitsBefore(written, place.column) : 0;
      const last = line === end.line ? unitsBefore(written, end.column) : written.length;
      for (let at = written.indexOf("@", first); at >= 0 && at < last; at = written.indexOf("@", at + 1)) {
        // An escaped @ is plain text, as in [literal \@{key} or @{key}].
        if (escapedAt(written, at)) continue;
        const braced = written.startsWith(`{${key}}`, at + 1);
        const found = braced ? null : keyAt(written, at);
        if (!braced && (found?.from !== at || found.key !== key)) continue;
        const from = at + (braced ? 2 : 1);
        places.push({ line: line - 1, from, to: from + key.length, braced });
      }
    }
  }
  return places;
}

/**
 * Writes `to` in place of `from` wherever the note cites it, in one change,
 * and says so with Undo, which puts each place back while the note is as
 * this change left it.
 */
async function changeKey(plugin, editor, from, to) {
  const file = plugin.app.workspace.getActiveFile?.();
  const current = (text) => {
    const buffer = editor.cm?.state.doc;
    return () => file === plugin.app.workspace.getActiveFile?.() && editor.getValue() === text
      && buffer === editor.cm?.state.doc;
  };
  const text = editor.getValue();
  const unchanged = current(text);
  const places = await keyPlaces(plugin, text, from);
  if (!unchanged()) throw new Error(word("noteChanged"));
  if (!places.length) return;
  const put = places.map(({ braced }) => (braced ? to : bracedKey(to)));
  editor.transaction({ changes: places.map(({ line, from: ch, to: end }, index) => ({ from: { line, ch }, to: { line, ch: end }, text: put[index] })) });
  const after = current(editor.getValue());
  undoNotice(word("keyChanged", { old: `@${from}`, new: `@${to}` }), () => {
    if (!after()) return;
    // Each place moved by what the earlier changes on its line added.
    const back = places.map(({ line, from: ch }, index) => {
      const before = places.slice(0, index).reduce((moved, one, earlier) => moved + (one.line === line ? put[earlier].length - from.length : 0), 0);
      return { from: { line, ch: ch + before }, to: { line, ch: ch + before + put[index].length }, text: from };
    });
    editor.transaction({ changes: back });
  });
}

/** The record a citation key names in the libraries, or null when none does. */
async function lookUp(plugin, key, whole = false, choose = null) {
  try {
    const shown = await plugin.engine.call("show", { item: { by: "key", value: key } });
    const data = plain(shown, shown.title);
    return whole ? shown : data;
  } catch (error) {
    if (error.data?.code === "not-found") return null;
    if (error.data?.reason === "ambiguous-key") {
      const message = word("sharedKey", { key: `@${key}` });
      if (!choose) throw new Error(message);
      const { hits } = await plugin.engine.call("search", { query: key, limit: 1000 });
      const matches = hits.filter(hit => plain(hit.item).citation_keys?.some(k => k.value === key));
      if (matches.length < 2) throw new Error(message);
      const options = matches.map(hit => {
        const item = reference(hit);
        const library = plugin.fileOf?.[item.id.library] || item.id.library;
        return { ...item, key, details: [item.details, library].filter(Boolean).join(" · ") };
      });
      new SharedKeyModal(plugin, choose, word("chooseReference", { key: `@${key}` }), options).open();
      return;
    }
    throw error;
  }
}
