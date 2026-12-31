// SPDX-License-Identifier: MIT
// Apps Script V8. `ibis gdocs files` puts ibisWords_, from the Ibis catalogue, before this.
function onInstall(e) { onOpen(e); }
function onOpen() {
  DocumentApp.getUi().createMenu(ibisWords_.app).addItem(ibisWords_.open, "showSidebar").addToUi();
}
function showSidebar() {
  DocumentApp.getUi().showSidebar(HtmlService.createHtmlOutputFromFile("sidebar").setTitle(ibisWords_.app));
}

// One text with its own positions: the tab's body, or one footnote. `plain`
// has a character for each of Docs' positions, U+FFFC where none is text and
// a line break right before each paragraph.
function story_(content) {
  const story = { lines: [], refs: [], linked: [], suggested: [], raised: [], plain: "" };
  (function walk(blocks, inside) {
    for (const block of blocks) {
      for (const row of block.table?.tableRows || []) for (const cell of row.tableCells) walk(cell.content, true);
      if (!block.paragraph) continue;
      // Docs leaves out a position of 0, where each footnote starts.
      block.startIndex = block.startIndex ?? 0;
      block.inside = inside;
      block.text = block.paragraph.elements.map(e => {
        e.startIndex = e.startIndex ?? 0;
        if (e.footnoteReference) story.refs.push(e);
        if (e.textRun?.textStyle?.baselineOffset === "SUPERSCRIPT") story.raised.push(e);
        if (e.textRun?.textStyle?.link) story.linked.push(e);
        if (e.textRun?.suggestedInsertionIds?.length || e.textRun?.suggestedDeletionIds?.length) story.suggested.push(e);
        return e.textRun?.content ?? "\ufffc".repeat(e.endIndex - e.startIndex);
      }).join("");
      const { plain } = story;
      story.plain = (plain.length < block.startIndex ? plain.padEnd(block.startIndex - 1, "\ufffc") + "\n" : plain) + block.text;
      story.lines.push(block);
    }
  })(content, false);
  return story;
}

// The last characters before a place in its paragraph. U+0002 is a note's mark.
function lead_({ plain, refs }, index) {
  const line = plain.lastIndexOf("\n", index - 1) + 1;
  const chars = Array.from(plain.slice(line, index)).slice(-2);
  if (refs.some(r => r.endIndex === index)) chars[chars.length - 1] = "\u0002";
  return chars.join("");
}

const same_ = text => text.replace(/[\r\v]/g, "\n");

// Apps Script supplies the caret. Docs v1 supplies the revision, absolute
// UTF-16 offsets and the footnote segments used by batchUpdate. Both have to
// show the same text up to the caret, or nobody knows where it stands.
function cursor_(doc, ctx) {
  const caret = doc.getCursor();
  if (!caret) return null;
  const type = DocumentApp.ElementType;
  const child = caret.getElement();
  const text = child.getType() === type.TEXT;
  const p = text ? child.getParent() : child;
  const list = p.getType() === type.LIST_ITEM;
  if (p.getType() !== type.PARAGRAPH && !list) return null;
  const path = [];
  let section = p, kind;
  do {
    const up = section.getParent();
    if (!up) return null;
    path.unshift(up.getChildIndex(section));
    section = up;
    kind = up.getType();
  } while ([type.TABLE_CELL, type.TABLE_ROW, type.TABLE].includes(kind));
  // The text itself is "", a note is its ID. Google drops null on the way to the sidebar.
  let segment = "", content = ctx.body.body.content;
  if (kind === type.FOOTNOTE_SECTION) {
    // Apps Script doesn't name the note. Two notes that say the same can't be told apart.
    // It also leaves out what is no text, such as an equation.
    const words = text => same_(text).replaceAll("\ufffc", "").trim();
    const said = words(section.getText());
    const notes = Object.keys(ctx.notes).filter(id => words(ctx.notes[id].plain) === said);
    if (notes.length !== 1) return null;
    [segment] = notes;
    content = ctx.body.footnotes[segment].content;
  } else if (kind !== type.BODY_SECTION) return null;
  const blocks = content.filter(l => !l.sectionBreak);
  const [block, ...rest] = path;
  let line = blocks[block];
  while (rest.length) {
    const [row, cell, inner] = rest.splice(0, 3);
    line = line?.table?.tableRows[row]?.tableCells[cell]?.content[inner];
  }
  if (!line?.paragraph) return null;
  const story = segment ? ctx.notes[segment] : ctx.main;
  let index = line.startIndex;
  const stands = said => same_(story.plain.slice(index, index + said.length)) === same_(said);
  const stop = text ? p.getChildIndex(child) : caret.getOffset();
  for (let i = 0; i < stop; i++) {
    const el = p.getChild(i);
    if (el.getType() === type.TEXT) {
      const said = el.asText().getText();
      if (!stands(said)) return null;
      index += said.length;
    } else {
      // A footnote, image, equation or date is one child here, and as long
      // as Docs v1 says it is.
      const other = line.paragraph.elements.find(e => e.startIndex === index && !e.textRun);
      if (!other) return null;
      index = other.endIndex;
    }
  }
  if (text) {
    if (!stands(child.asText().getText())) return null;
    index += caret.getOffset();
  }
  if (index < line.startIndex || index >= line.endIndex) return null;
  const paragraph = l => {
    const outline_level = Number(l.paragraph.paragraphStyle?.namedStyleType?.match(/^HEADING_([1-6])$/)?.[1]) || null;
    // Only heading names and the character before the caret inform placement.
    return { text: outline_level ? l.text.trim() : l.text.trim() ? "x" : "", outline_level };
  };
  const top = !segment && !line.inside;
  const previous = top && blocks[block - 1];
  const mark = segment && ctx.main.refs.findIndex(r => r.footnoteReference.footnoteId === segment);
  const { plain } = story;
  const digest = text => Utilities.base64EncodeWebSafe(
    Utilities.computeDigest(Utilities.DigestAlgorithm.SHA_256, text, Utilities.Charset.UTF_8));
  const lead = plain.slice(Math.max(plain.lastIndexOf("\n", index - 1) + 1, index - 40), index);
  const tail = plain.slice(index, Math.min(plain.indexOf("\n", index), index + 40));
  const repeated = words => plain.indexOf(words) !== plain.lastIndexOf(words);
  return { index, segment, before: segment ? mark : ctx.main.refs.filter(r => r.startIndex < index).length,
    at: segment ? ctx.main.refs[mark].startIndex : index,
    // A bibliography between list items would become some.
    boundary: top && !list && (index === line.startIndex || index === line.endIndex - 1),
    facts: { selection: "caret", paragraph: paragraph(line),
      previous: previous?.paragraph ? paragraph(previous) : null,
      outline: ctx.main.lines.map(paragraph).filter(p => p.outline_level),
      preceding: Array.from(lead_(story, index)).at(-1) || "",
      following: story.refs.some(r => r.startIndex === index) ? "\u0002" : "" },
    lead: digest(lead), tail, twice: repeated(lead), repeatedPassage: repeated(lead + tail),
    above: digest(plain.slice(0, index)), below: digest(plain.slice(index)) };
}

// Object keys can cross the sidebar bridge in a different order.
function ordered_(value) {
  return JSON.stringify(value, (_, v) => v && typeof v === "object" && !Array.isArray(v)
    ? Object.fromEntries(Object.keys(v).sort().map(k => [k, v[k]])) : v);
}

function print_(ctx) {
  return Utilities.base64EncodeWebSafe(Utilities.computeDigest(
    Utilities.DigestAlgorithm.SHA_256, ordered_(ctx.body), Utilities.Charset.UTF_8));
}

function unchanged_(ctx, before) {
  return ctx.revision === before.revision || print_(ctx) === before.print;
}

function context_(tab = DocumentApp.getActiveDocument().getActiveTab().getId()) {
  const doc = DocumentApp.getActiveDocument();
  const id = doc.getId();
  const data = Docs.Documents.get(id, { includeTabsContent: true });
  const tabs = [...data.tabs];
  for (const t of tabs) tabs.push(...(t.childTabs || []));
  const body = tabs.find(t => t.tabProperties.tabId === tab)?.documentTab;
  if (!body || data.documentId !== id) throw Error("actionDocumentChanged");
  const main = story_(body.body.content);
  const notes = Object.fromEntries(main.refs.map(({ footnoteReference: { footnoteId } }) =>
    [footnoteId, story_(body.footnotes[footnoteId].content)]));
  const ctx = { id, tab, revision: data.revisionId, body, main, notes, refs: main.refs, names: new Map() };
  ctx.cursor = cursor_(doc, ctx);
  return ctx;
}

function within_(elements, from, to) { return elements.some(e => e.startIndex < to && from < e.endIndex); }

// Each range carries its own code and preferences, and marks only the citation
// itself, in the text or in its note. A copy may have a new document, tab,
// range and footnote ID. Never use any of those as storage keys.
// A citation Ibis can't write again is `held`, with what stands in the way: it stays, and so does the rest.
function snapshot_(ctx) {
  const { id, tab, revision, cursor, body, main, notes, names } = ctx;
  const grouped = new Map();
  for (const group of Object.values(body.namedRanges || {})) {
    for (const named of group.namedRanges) {
      const m = /^ibis_([\w-]+)\.(\d+)\.(\d+)\.(.+)$/.exec(named.name);
      if (!m) continue;
      const [, key, n, count, chunk] = m;
      if (!names.has(key)) names.set(key, []);
      names.get(key).push(named.namedRangeId);
      const [first] = named.ranges, last = named.ranges.at(-1);
      const segment = first.segmentId || "";
      const from = first.startIndex ?? 0, to = last.endIndex;
      const entry = grouped.get(key) || { from, to, segment, count: +count, parts: new Map(), held: null };
      // Docs can split a range when somebody edits inside it.
      if (named.ranges.length !== 1 || entry.from !== from || entry.to !== to || entry.segment !== segment) entry.held = "split";
      entry.parts.set(+n, chunk);
      grouped.set(key, entry);
    }
  }
  const fields = [];
  let prefs = null, source = null;
  const marks = [];
  for (const [key, { from, to, segment, count, parts, held }] of grouped) {
    let data = null;
    try {
      const encoded = Array.from({ length: count }, (_, i) => parts.get(i)).join("");
      data = JSON.parse(Utilities.newBlob(Utilities.base64DecodeWebSafe(encoded)).getDataAsString());
    } catch { /* The engine names the citation that lost its data. */ }
    if (data) {
      data.prefs = barePrefs_(data.prefs, marks);
      if (!data.prefs || (prefs && (prefs !== data.prefs || source !== data.source))) throw Error("missing");
      ({ prefs, source } = data);
    }
    if (key === "prefs") continue;
    const story = segment ? notes[segment] : main;
    const mark = segment && main.refs.findIndex(r => r.footnoteReference.footnoteId === segment);
    if (!story || !(from < to)) continue;
    const text = story.plain.slice(from, to);
    const bibl = key === "bibl";
    fields.push({ id: key, layout: data?.layout, from, to, segment, note: !!segment,
      at: segment ? main.refs[mark].startIndex : from,
      before: segment ? mark : main.refs.filter(r => r.startIndex < from).length,
      lead: lead_(story, from),
      code: data?.code || (bibl ? " ADDIN ZOTERO_BIBL {" : " ADDIN ZOTERO_ITEM CSL_CITATION {"),
      broken: !data?.code,
      held: within_(story.suggested, from, to) ? "suggestion"
        // Ibis writes no links, so one here is the person's.
        : within_(story.linked, from, to) ? "link"
        : text.includes("\ufffc") ? "object" : !bibl && text.includes("\n") ? "break" : held,
      text: text.replaceAll("\n", "\r"),
      around: [story.plain.slice(Math.max(0, from - 24), from), story.plain.slice(to, to + 24)] });
  }
  sort_(fields);
  fields.forEach((f, i) => {
    const last = fields[i - 1];
    if (last && last.segment === f.segment && f.from < last.to) for (const each of [f, last]) each.held = each.held || "split";
  });
  // What a note says decides whether its citations can leave it.
  const said = Object.fromEntries(main.refs.map(r => {
    const { footnoteId } = r.footnoteReference;
    return [footnoteId, { lead: lead_(main, r.startIndex), text: notes[footnoteId].plain }];
  }).filter(([id]) => fields.some(f => f.segment === id)));
  return { id, tab, revision, print: print_(ctx), fields, cursor, prefs, source, marks, notes: said };
}

// Each changed range carries its own step. Editing one citation must
// not replace every other range just to copy that step onto it.
function barePrefs_(prefs, marks = []) {
  return prefs?.replace(/<pref name="ibisStep" value="[a-f0-9]{64}:([a-f0-9]{64})"\/>/, (_, mark) => {
    if (!marks.includes(mark)) marks.push(mark);
    return "";
  });
}

function sort_(fields) { return fields.sort((a, b) => a.at - b.at || a.from - b.from); }

function readDocument() { return snapshot_(context_()); }

function anchor_(requests, target, field, prefs, source) {
  // Every write is told apart from the last, for when only its reply is lost.
  const turn = Math.random().toString(36).slice(2, 8);
  const encoded = Utilities.base64EncodeWebSafe(JSON.stringify({ code: field.code, layout: field.layout, prefs, source, turn }), Utilities.Charset.UTF_8);
  const parts = encoded.match(/.{1,190}/g);
  parts.forEach((part, i) => {
    const name = 'ibis_' + field.id + '.' + i + '.' + parts.length + '.' + part;
    if (name.length > 256) throw Error("storage");
    requests.push({ createNamedRange: { name, range: { ...target, startIndex: field.from, endIndex: field.to } } });
  });
}

function styleRuns_(out, target, start, paragraphs) {
  let at = start;
  for (const runs of paragraphs) {
    for (const run of runs) {
      if (!run.text) continue;
      const range = { ...target, startIndex: at, endIndex: at + run.text.length };
      const textStyle = { link: undefined, bold: !!run.bold, italic: !!run.italic, underline: !!run.underline, smallCaps: !!run.small_caps,
        baselineOffset: run.script === "superscript" ? "SUPERSCRIPT" : run.script === "subscript" ? "SUBSCRIPT" : "NONE" };
      out.push({ updateTextStyle: { range, textStyle, fields: Object.keys(textStyle).join(",") } });
      at = range.endIndex;
    }
    at++;
  }
}

function paragraph_(out, tabId, startIndex, endIndex, level, indent) {
  const left = indent?.left_points || 0;
  const paragraphStyle = { namedStyleType: level ? "HEADING_" + level : "NORMAL_TEXT",
    indentStart: { magnitude: left, unit: "PT" },
    indentFirstLine: { magnitude: left + (indent?.first_line_points || 0), unit: "PT" } };
  out.push({ updateParagraphStyle: { range: { tabId, startIndex, endIndex }, paragraphStyle,
    fields: Object.keys(paragraphStyle).join(",") } });
}

// The formatting a person's own wording keeps when its citation moves.
function runs_(ctx, f) {
  return (f.segment ? ctx.notes[f.segment] : ctx.main).lines.flatMap(l => l.paragraph.elements).flatMap(e => {
    const { content, textStyle: s = {} } = e.textRun || {};
    const text = content?.slice(Math.max(0, f.from - e.startIndex), Math.max(0, f.to - e.startIndex));
    return text ? [{ text, bold: s.bold, italic: s.italic, underline: s.underline, small_caps: s.smallCaps,
      script: s.baselineOffset?.toLowerCase() }] : [];
  });
}

// Docs leaves these out of what it inserts, and every place after them is then
// counted wrong. The engine filters what it writes; nothing else goes in either.
const stripped_ = /[\u0000-\u0008\u000c-\u001f\ue000-\uf8ff]/;

// Changes go from the end of the document to its start, so a change never
// moves a place that is still to come. Docs moves the ranges of all others
// itself, and text put right beside a range never joins it.
// `moves` holds the engine's steps by field: a note's citation comes out after
// the text `before`, one in the text goes into a note without the text `remove`.
function plan_(ctx, fields, pending, prefs, edits, moves, source, renew) {
  const tabId = ctx.tab;
  const byId = new Map(edits.map(e => [e.id, e]));
  if (byId.size !== edits.length || edits.some(e => !fields.some(f => f.id === e.id && f.code === e.expect)) ||
      Object.keys(moves).some(id => !fields.some(f => f.id === id && !f.held))) throw Error("actionDocumentChanged");
  // A new note's mark goes in first, in a batch of its own.
  const enters = f => f.id === pending?.id ? pending.note && !f.segment : moves[f.id]?.remove != null;
  const entry = f => f.from - (moves[f.id]?.remove?.length || 0);
  const marks = fields.filter(enters).map(entry);
  const shifted = index => index + marks.filter(m => m <= index).length;
  const create = [], changes = [], stale = [], left = new Set();
  // When a field goes, its own range cannot carry the proof of Undo.
  let witness = edits.some(e => e.code === "");
  let anchored = 0;
  for (const f of [...fields].reverse()) {
    const fresh = f.id === pending?.id, bibl = f.id === "bibl";
    const edit = byId.get(f.id), move = moves[f.id];
    const written = edit && !edit.code_only;
    if (fresh && !written || written && f.held) throw Error("actionDocumentChanged");
    if (!written && !move) {
      const same = !edit && !renew && !f.adopt && !witness;
      if (!f.broken) anchored++;
      if (same || f.broken) continue;
      witness = false;
      stale.push(f.id);
      const at = f.segment ? f.from : shifted(f.from);
      anchor_(changes, { tabId, ...(f.segment && { segmentId: f.segment }) },
        { id: f.id, layout: f.layout, code: edit?.code ?? f.code, from: at, to: at + f.to - f.from }, prefs, source);
      continue;
    }
    stale.push(f.id);
    const paragraphs = written ? edit.paragraphs : [runs_(ctx, f)];
    const value = paragraphs.map(runs => runs.map(r => r.text).join("")).join("\n");
    if (!value && (fresh || !bibl && edit?.code !== "")) throw Error("nothingCited");
    const width = f.to - f.from;
    let target = { tabId, ...(f.segment && { segmentId: f.segment }) };
    let start = f.segment ? f.from : shifted(f.from);
    let prefix = "", suffix = "", gone = width;
    const heads = [];
    if (!value && f.layout === "note" && f.segment && f.from === 1 &&
        ctx.notes[f.segment].plain === " " + f.text + "\n" && !ctx.notes[f.segment].suggested.length &&
        !ctx.main.suggested.some(e => e.startIndex <= f.at && f.at < e.endIndex)) {
      // Only the note created with this citation, still otherwise empty.
      const startIndex = shifted(f.at);
      changes.push({ deleteContentRange: { range: { tabId, startIndex, endIndex: startIndex + 1 } } });
      continue;
    }
    if (enters(f)) {
      const index = entry(f);
      create.push({ createFootnote: { location: { tabId, index } } });
      const length = f.to - index, startIndex = shifted(index);
      if (length) changes.push({ deleteContentRange: { range: { tabId, startIndex, endIndex: startIndex + length } } });
      // The new segment starts with a space and its mandatory final newline.
      target = { tabId, segmentId: { slot: create.length - 1 } };
      start = 1;
      gone = 0;
    } else if (move) {
      target = { tabId };
      start = shifted(f.at);
      prefix = move.before;
      gone = 0;
      // The note goes with its mark.
      if (!left.has(f.segment)) changes.push({ deleteContentRange: { range: { tabId, startIndex: start, endIndex: start + 1 } } });
      left.add(f.segment);
    } else if (!value && Array.isArray(f.layout) && f.layout.length === 2 &&
               f.layout.every(s => typeof s === "string") && !f.segment) {
      // Only the spaces, heading and breaks inserted with this list, still beside it.
      const [head, tail] = f.layout;
      const from = f.from - head.length, to = f.to + tail.length;
      const { plain, suggested } = ctx.main;
      const fits = bibl
        ? /^\n{0,2}(?:[^\n]+\n)?$/.test(head) && ["", "\n"].includes(tail) && !head.includes("\ufffc") &&
          (from === 1 || !head || head.startsWith("\n") || plain[from - 1] === "\n") && (tail || plain[to] === "\n")
        : ["", " "].includes(head) && ["", " "].includes(tail);
      if (fits && from >= 1 && to < plain.length &&
          plain.slice(from, f.from) === head && plain.slice(f.to, to) === tail &&
          !within_(suggested, from, to) &&
          !fields.some(o => o !== f && !o.segment && o.from < to && from < o.to)) {
        start -= head.length;
        gone = to - from;
      }
    } else if (fresh) {
      let placed = false;
      const inline = !f.segment && ctx.main.plain[f.from];
      for (const step of pending.steps) {
        if (step.step === "paragraph-after" && inline === "\n") prefix += "\n";
        if (step.step === "insert-text") placed ? suffix += step.text : prefix += step.text;
        if (step.step === "insert-field") placed = true;
        if (step.step === "paragraph-before") {
          heads.push([start + prefix.length, step]);
          prefix += step.text + "\n";
        }
      }
      if (bibl && inline !== "\n") suffix = "\n";
    }
    const text = prefix + value + suffix;
    if (stripped_.test(text)) throw Error("stripped");
    const from = start + prefix.length, to = from + value.length;
    if (text) changes.push({ insertText: { location: { ...target, index: start }, text } });
    if (gone) changes.push({ deleteContentRange: { range: { ...target, startIndex: start + text.length, endIndex: start + text.length + gone } } });
    for (const [index, step] of heads) paragraph_(changes, tabId, index, index + step.text.length + 1, -1 - step.style);
    if (!value || edit?.code === "") continue;
    if (bibl) paragraph_(changes, tabId, from, to, 0, edit.indent);
    if (prefix && !bibl) styleRuns_(changes, target, start, [[{ text: prefix }]]);
    styleRuns_(changes, target, from, paragraphs);
    if (suffix && !bibl) styleRuns_(changes, target, to, [[{ text: suffix }]]);
    const layout = fresh && enters(f) ? "note" : fresh && (prefix || suffix) ? [prefix, suffix] : f.layout;
    anchor_(changes, target, { id: f.id, layout, code: edit?.code ?? f.code, from, to }, prefs, source);
    anchored++;
  }
  // The preferences outlive the last citation, on the tab's first character.
  if (anchored) stale.push("prefs");
  else if (prefs && (witness || renew || !ctx.names.has("prefs"))) {
    stale.push("prefs");
    anchor_(changes, { tabId }, { id: "prefs", from: 1, to: 2 }, prefs, source);
  }
  const requests = stale.flatMap(id => ctx.names.get(id) || []).map(namedRangeId =>
    ({ deleteNamedRange: { namedRangeId, tabsCriteria: { tabIds: [tabId] } } })).concat(changes);
  return { requests, create };
}

function commit_(ctx, { create, requests }, retry) {
  function batch(changes, revision) {
    if (!revision) throw Error("actionDocumentChanged");
    return Docs.Documents.batchUpdate({ writeControl: { requiredRevisionId: revision }, requests: changes }, ctx.id);
  }
  let revision = ctx.revision, ids = null;
  try {
    // Docs allocates segment IDs. Stage only blank references, the last one
    // first. No field data is touched until the single guarded content batch.
    if (create.length) {
      const result = batch(create, revision);
      revision = result.writeControl.requiredRevisionId;
      ids = result.replies.map(r => r.createFootnote.footnoteId);
      for (const request of requests) {
        const op = request.insertText || request.updateTextStyle || request.createNamedRange;
        const target = op?.location || op?.range;
        if (target?.segmentId?.slot != null) target.segmentId = ids[target.segmentId.slot];
      }
    }
    batch(requests, revision);
  } catch (failure) {
    // Only an explicit revision refusal before the first batch can
    // be tried again. A lost answer needs evidence from the document.
    if (retry && !ids && /revision/i.test(failure.message)) {
      const next = context_();
      if (next.id === ctx.id && next.tab === ctx.tab && next.revision !== revision &&
          print_(next) === print_(ctx)) return retry(next);
    }
    // The document says that nothing of it is in.
    if (!settled_(ctx, create, requests, ids, batch)) throw Error(failure.message + " (unwritten)");
  }
  return true;
}

// After a failure the document itself says how far the change came, even when a
// reply was lost or somebody wrote in it meanwhile: all of it is in, or only
// the blank footnotes staged for it. Docs' own reply names those, and they go.
// Without it nobody can tell them from somebody else's: they stay, and the
// person hears of them.
function settled_(ctx, create, requests, ids, batch) {
  const now = context_(ctx.tab);
  const names = ({ body }) => new Set(Object.values(body.namedRanges || {}).flatMap(g => g.namedRanges.map(n => n.name)));
  const [earlier, there] = [names(ctx), names(now)];
  const planned = requests.flatMap(r => r.createNamedRange?.name ?? []);
  if (planned.some(name => !earlier.has(name)) && planned.every(name => there.has(name))) return true;
  const idOf = ref => ref.footnoteReference.footnoteId;
  const blank = ref => now.body.footnotes[idOf(ref)].content.every(l =>
    l.paragraph?.elements.every(e => e.textRun && !e.textRun.content.trim()));
  const staged = now.refs.filter(ref =>
    (ids ? ids.includes(idOf(ref)) : create.length && !ctx.body.footnotes?.[idOf(ref)]) && blank(ref));
  if (!staged.length) return false;
  if (!ids) throw Error("blankNotes");
  try {
    batch(staged.reverse().map(({ startIndex, endIndex }) =>
      ({ deleteContentRange: { range: { tabId: ctx.tab, startIndex, endIndex } } })), now.revision);
  } catch { throw Error("blankNotes"); }
  return false;
}

// Another person may type meanwhile. What Ibis read has to stand, wherever it
// is now: every citation, its note's number and the text before it. The write itself is refused if anything moves after this.
function stands_(now, before) {
  const seen = ({ prefs, source, fields, notes }) => ordered_([prefs, source, notes,
    fields.map(({ id, code, text, segment, before, lead, held, layout }) => [id, code, text, segment, before, lead, held, layout])]);
  return seen(now) === seen(before);
}

function stays_(now, before) {
  if (!now || !before) return false;
  const facts = c => ordered_([c.segment, c.before, c.boundary, c.facts]);
  if (facts(now) !== facts(before)) return false;
  const sameAbove = now.above === before.above, sameBelow = now.below === before.below;
  if (sameAbove && sameBelow) return true;
  // A matching passage may be the surviving copy after the original was deleted.
  if (before.repeatedPassage) return false;
  if (sameAbove) return !!before.tail && now.tail.startsWith(before.tail);
  // Someone typing before the caret may have repeated its last words.
  return sameBelow && now.lead === before.lead && !now.twice;
}

function applyEdits(before, pending, prefs, edits, moves, adopted = []) {
  return apply_(context_(), before, pending, prefs, edits, moves, adopted, true);
}

function apply_(ctx, before, pending, prefs, edits, moves, adopted, retry) {
  if (ctx.id !== before.id || ctx.tab !== before.tab) return false;
  const now = snapshot_(ctx);
  if (!stands_(now, before)) return false;
  const { fields, source } = now;
  // The citation goes where the caret stood when the person asked for it, also
  // if they clicked elsewhere since. Only a document that changed has to show
  // where that is now.
  const cursor = unchanged_(ctx, before) ? before.cursor : stays_(now.cursor, before.cursor) ? now.cursor : null;
  if (adopted.length) {
    // Text that becomes a citation has to stand exactly where the person saw it.
    if (!unchanged_(ctx, before)) return false;
    for (const f of adopted) {
      if (fields.some(o => o.id === f.id || o.segment === f.segment && o.from < f.to && f.from < o.to)) return false;
      fields.push({ ...f, adopt: true });
    }
    sort_(fields);
  }
  if (pending) {
    if (!cursor || fields.some(f => f.id === pending.id) ||
        fields.some(f => f.segment === cursor.segment && f.from < cursor.index && cursor.index < f.to) ||
        pending.place !== place_(fields, cursor)) return false;
    fields.splice(pending.place, 0, { ...pending, segment: cursor.segment, at: cursor.at, from: cursor.index, to: cursor.index });
  }
  const { requests, create } = plan_(ctx, fields, pending, prefs, edits, moves, source, barePrefs_(prefs) !== now.prefs);
  return !requests.length || commit_(ctx, { requests, create },
    retry && (next => apply_(next, before, pending, prefs, edits, moves, adopted, false)));
}

// How many fields stand before the caret.
function place_(fields, cursor) {
  return fields.filter(f => f.segment === cursor.segment ? f.to <= cursor.index : f.at < cursor.at).length;
}

function unlinkAll(before) {
  const ctx = context_();
  if (ctx.id !== before.id || ctx.tab !== before.tab) return false;
  const now = snapshot_(ctx);
  if (!stands_(now, before)) return false;
  const requests = [...ctx.names.values()].flat().map(namedRangeId =>
    ({ deleteNamedRange: { namedRangeId, tabsCriteria: { tabIds: [ctx.tab] } } }));
  return !requests.length || commit_(ctx, { requests, create: [] });
}

// Where a story says a text by itself: a 1 isn't in 1980. A raised one is by
// itself right after a word too, as long as the raised text is no longer.
function said_({ plain, raised }, text) {
  const up = at => raised.some(e => e.startIndex <= at && at < e.endIndex);
  const word = ch => /[\p{L}\p{N}]/u.test(ch || "");
  const joined = (own, other) => word(plain[own]) && word(plain[other]) && up(own) === up(other);
  const found = [];
  for (let from = plain.indexOf(text), seen = 0; text && from >= 0 && seen < 50; from = plain.indexOf(text, from + 1), seen++) {
    const end = from + text.length;
    if (!joined(from, from - 1) && !joined(end - 1, end)) found.push(from);
  }
  return found;
}

// Where the tab says one of `texts` without a citation there. A paragraph cut
// or copied in Google Docs leaves its citations' ranges behind.
function findPlain(before, texts) {
  const ctx = context_();
  if (ctx.id !== before.id || ctx.tab !== before.tab || !unchanged_(ctx, before)) return null;
  const { fields } = snapshot_(ctx);
  const spots = [];
  const look = (story, segment, at, note) => {
    for (const text of texts) {
      for (const from of said_(story, text)) {
        const to = from + text.length;
        if (fields.some(f => f.segment === segment && f.from < to && from < f.to) ||
            within_(story.suggested, from, to)) continue;
        spots.push({ text, from, to, segment, note: !!segment, at: at ?? from,
          before: note ?? ctx.main.refs.filter(r => r.startIndex < from).length, lead: lead_(story, from),
          around: [story.plain.slice(Math.max(0, from - 24), from), story.plain.slice(to, to + 24)] });
      }
    }
  };
  look(ctx.main, "");
  ctx.main.refs.forEach((r, i) => look(ctx.notes[r.footnoteReference.footnoteId], r.footnoteReference.footnoteId, r.startIndex, i));
  return sort_(spots);
}

// Explicit Word import is the only time we bind fields to unmarked text
// without showing each one. Require one exact match per result, in order, in
// the same story. Somebody may have added notes since, so a note's number is no
// proof: every note that says the same has to be one of these citations, and
// one without letters has to be all its note says. In the text such a one could
// be any number, so it is raised or in brackets, and the person sees each in its
// place before anything is written: `sure` is their yes.
function locateWord(before, fields, sure) {
  return attachWord(before, fields, null, null, null, sure);
}

function attachWord(before, fields, prefs, edits, source, sure) {
  const ctx = context_();
  if (ctx.id !== before.id || ctx.tab !== before.tab || !unchanged_(ctx, before) ||
      snapshot_(ctx).prefs || !fields.length || edits && fields.length !== edits.length) return false;
  let last = { at: 0, to: 0, segment: "" };
  const unsure = [];
  for (const f of fields) {
    const text = f.text.replaceAll("\r", "\n");
    const ref = f.note ? ctx.refs[f.note - 1] : null;
    if (!text || text.includes("\ufffc") || f.note && (!ref || f.id === "bibl")) return false;
    const segment = ref?.footnoteReference.footnoteId ?? "";
    const story = segment ? ctx.notes[segment] : ctx.main, { plain, lines } = story;
    const [from, again] = said_(story, text);
    if (from == null || again != null) return false;
    const to = from + text.length;
    if (!/\p{L}/u.test(text)) {
      const bare = said => said.replace(/[\s.]+$/, "").trim();
      const up = story.raised.some(e => e.startIndex <= from && from < e.endIndex);
      if (segment ? bare(plain) !== bare(text) : !up && !/^[[(].*[\])]$/.test(text)) return false;
      if (!segment) unsure.push([plain.slice(Math.max(0, from - 24), from), text, plain.slice(to, to + 24)].join("").trim());
    }
    const owns = i => fields.some(o => o.note === i + 1 && o.text === f.text);
    if (segment && ctx.refs.some((r, i) => said_(ctx.notes[r.footnoteReference.footnoteId], text).length && !owns(i))) return false;
    if (f.id === "bibl" ? !lines.some(l => l.startIndex === from) || plain[to] !== "\n" : text.includes("\n")) return false;
    Object.assign(f, { segment, from, to, at: ref?.startIndex ?? from });
    if (f.at < last.at || f.at === last.at && (f.segment !== last.segment || from < last.to) ||
        !segment && !last.segment && from < last.to) return false;
    last = f;
  }
  if (unsure.length && !sure) return { unsure };
  return !edits || commit_(ctx, plan_(ctx, fields, null, prefs, edits, {}, source, true));
}
