// SPDX-License-Identifier: MIT
// Apps Script V8. The build supplies ibisWords_ from the Ibis catalogue.
function onInstall(e) { onOpen(e); }
function onOpen() {
  DocumentApp.getUi().createAddonMenu().addItem(ibisWords_.app, "showSidebar").addToUi();
}
function showSidebar() {
  DocumentApp.getUi().showSidebar(HtmlService.createHtmlOutputFromFile("sidebar").setTitle(ibisWords_.app));
}

// Apps Script supplies the caret. Docs v1 supplies the revision, absolute
// UTF-16 offsets and the footnote segments used by batchUpdate.
function cursor_(doc, lines, refs) {
  const caret = doc.getCursor();
  if (!caret) return null;
  const type = DocumentApp.ElementType;
  const child = caret.getElement();
  const text = child.getType() === type.TEXT;
  const p = text ? child.getParent() : child;
  const list = p.getType() === type.LIST_ITEM;
  if ((p.getType() !== type.PARAGRAPH && !list) || p.getParent().getType() !== type.BODY_SECTION) return null;
  const block = p.getParent().getChildIndex(p);
  const line = lines[block];
  if (!line?.paragraph) return null;
  let index = line.startIndex;
  const stop = text ? p.getChildIndex(child) : caret.getOffset();
  for (let i = 0; i < stop; i++) {
    const el = p.getChild(i);
    if (el.getType() === type.TEXT) index += el.asText().getText().length;
    else {
      // A footnote, image, equation or date is one child here, and as long
      // as Docs v1 says it is.
      const other = line.paragraph.elements.find(e => e.startIndex === index && !e.textRun);
      if (!other) return null;
      index = other.endIndex;
    }
  }
  if (text) index += caret.getOffset();
  if (index < line.startIndex || index >= line.endIndex) return null;
  const paragraph = l => {
    const outline_level = Number(l.paragraph.paragraphStyle?.namedStyleType?.match(/^HEADING_([1-6])$/)?.[1]) || null;
    // Only heading names and the character before the caret inform placement.
    return { text: outline_level ? l.text.trim() : l.text.trim() ? "x" : "", outline_level };
  };
  return { index, before: refs.filter(r => r.startIndex < index).length,
    // A bibliography between list items would become some.
    boundary: !list && (index === line.startIndex || index === line.endIndex - 1),
    facts: { selection: "caret", paragraph: paragraph(line),
      previous: lines[block - 1]?.paragraph ? paragraph(lines[block - 1]) : null,
      outline: lines.filter(l => l.paragraph).map(paragraph).filter(p => p.outline_level),
      preceding: Array.from(line.text.slice(0, index - line.startIndex)).at(-1) || "" } };
}

function context_(tab = DocumentApp.getActiveDocument().getActiveTab().getId()) {
  const doc = DocumentApp.getActiveDocument();
  const id = doc.getId();
  const data = Docs.Documents.get(id, { includeTabsContent: true });
  const tabs = [...data.tabs];
  for (const t of tabs) tabs.push(...(t.childTabs || []));
  const body = tabs.find(t => t.tabId === tab)?.documentTab;
  if (!body || data.documentId !== id) throw Error("actionDocumentChanged");
  const lines = body.body.content.filter(l => !l.sectionBreak);
  const refs = [];
  let plain = "";
  for (const l of lines) {
    if (!l.paragraph) continue;
    l.text = l.paragraph.elements.map(e => {
      if (e.footnoteReference) refs.push(e);
      return e.textRun?.content ?? "\ufffc".repeat(e.endIndex - e.startIndex);
    }).join("");
    plain = plain.padEnd(l.startIndex, "\ufffc") + l.text;
  }
  const cursor = cursor_(doc, lines, refs);
  if (cursor) {
    const digest = text => Utilities.base64EncodeWebSafe(
      Utilities.computeDigest(Utilities.DigestAlgorithm.SHA_256, text, Utilities.Charset.UTF_8));
    const { index } = cursor;
    const lead = plain.slice(Math.max(plain.lastIndexOf("\n", index - 1) + 1, index - 40), index);
    Object.assign(cursor, { lead: digest(lead), twice: plain.indexOf(lead) !== plain.lastIndexOf(lead),
      above: digest(plain.slice(0, index)), below: digest(plain.slice(index)) });
  }
  return { id, tab, revision: data.revisionId, body, plain, refs, cursor, names: [] };
}

// Each range carries its own code and preferences. A copy may have a new
// document, tab, range and footnote ID. Never use any of those as storage keys.
function snapshot_(ctx) {
  const { id, tab, revision, cursor, refs, plain, body } = ctx;
  const grouped = new Map();
  for (const group of Object.values(body.namedRanges || {})) {
    for (const named of group.namedRanges) {
      if (!named.name.startsWith("ibis_")) continue;
      const m = /^ibis_([\w-]+)\.(\d+)\.(\d+)\.(.+)$/.exec(named.name);
      const [range] = named.ranges;
      if (!m || named.ranges.length !== 1 || range.segmentId || range.startIndex >= range.endIndex) throw Error("missing");
      const [, key, n, count, chunk] = m;
      const entry = grouped.get(key) || { from: range.startIndex, to: range.endIndex, count: +count, parts: new Map() };
      if (entry.from !== range.startIndex || entry.to !== range.endIndex || +count !== entry.count ||
          +n >= entry.count || entry.parts.has(+n)) throw Error("missing");
      entry.parts.set(+n, chunk);
      grouped.set(key, entry);
      ctx.names.push(named.namedRangeId);
    }
  }
  const fields = [];
  let prefs = null, source = null;
  for (const [key, { from, to, count, parts }] of grouped) {
    if (parts.size !== count) throw Error("missing");
    let data;
    try {
      const encoded = Array.from({ length: count }, (_, i) => parts.get(i)).join("");
      data = JSON.parse(Utilities.newBlob(Utilities.base64DecodeWebSafe(encoded)).getDataAsString());
    } catch { throw Error("missing"); }
    if (!data?.prefs || (prefs && (prefs !== data.prefs || source !== data.source))) throw Error("missing");
    ({ prefs, source } = data);
    if (key === "prefs") continue;
    const before = refs.filter(r => r.startIndex < from).length;
    const ref = refs[before];
    let text = plain.slice(from, to), segment = null;
    if (data.note) {
      if (ref?.startIndex !== from || ref.endIndex !== to || key === "bibl") throw Error("missing");
      segment = ref.footnoteReference.footnoteId;
      const content = body.footnotes[segment].content;
      if (content.length !== 1 || !content[0].paragraph?.elements.every(e => e.textRun)) throw Error("missing");
      text = content[0].paragraph.elements.map(e => e.textRun.content).join("");
      if (!text.startsWith(" ") || !text.endsWith("\n")) throw Error("missing");
      text = text.slice(1, -1);
    } else if (text.includes("\ufffc") || text.length !== to - from ||
               (key === "bibl" ? (from > 1 && plain[from - 1] !== "\n") || plain[to] !== "\n" : text.includes("\n"))) {
      throw Error("missing");
    }
    // The end of the text before it in its paragraph, for the engine to space a move.
    const line = plain.lastIndexOf("\n", from - 1) + 1;
    const lead = Array.from(plain.slice(Math.max(line, 1), from)).slice(-2).join("");
    fields.push({ id: key, from, to, before, note: segment ? before + 1 : 0, segment,
      lead, wrote: data.wrote || "", code: data.code, text: text.replaceAll("\n", "\r") });
  }
  fields.sort((a, b) => a.from - b.from);
  if (fields.some((f, i) => !f.code || f.from < 1 || f.from < fields[i - 1]?.to)) throw Error("missing");
  return { id, tab, revision, fields, cursor, prefs, source };
}

function readDocument() { return snapshot_(context_()); }

function anchor_(requests, tabId, field, prefs, source) {
  const encoded = Utilities.base64EncodeWebSafe(JSON.stringify({ code: field.code, note: !!field.note, wrote: field.wrote, prefs, source }), Utilities.Charset.UTF_8);
  const parts = encoded.match(/.{1,180}/g);
  parts.forEach((part, i) => {
    const name = 'ibis_' + field.id + '.' + i + '.' + parts.length + '.' + part;
    if (name.length > 256) throw Error("storage");
    requests.push({ createNamedRange: { name, range: { tabId, startIndex: field.from, endIndex: field.to } } });
  });
}

function styleRuns_(out, target, start, paragraphs) {
  let at = start;
  for (const runs of paragraphs) {
    for (const run of runs) {
      if (!run.text) continue;
      const range = { ...target, startIndex: at, endIndex: at + run.text.length };
      const textStyle = { link: run.link, bold: !!run.bold, italic: !!run.italic, underline: !!run.underline, smallCaps: !!run.small_caps,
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
  const elements = f.segment ? ctx.body.footnotes[f.segment].content[0].paragraph.elements
    : ctx.body.body.content.flatMap(l => l.paragraph?.elements || []);
  // The generated space and final newline stand outside a note's citation.
  let at = f.segment ? -1 : null;
  return elements.flatMap(e => {
    const { content, textStyle: s = {} } = e.textRun || {};
    if (!content) return [];
    const start = at ?? e.startIndex - f.from;
    if (at !== null) at += content.length;
    const text = content.slice(Math.max(0, -start), Math.max(0, f.text.length - start));
    return text ? [{ text, bold: s.bold, italic: s.italic, underline: s.underline, small_caps: s.smallCaps, link: s.link,
      script: s.baselineOffset?.toLowerCase() }] : [];
  });
}

// All ranges use the same coordinate space. Re-anchor them only after the
// text edits, so inserting exactly on a boundary never grows its neighbour.
// `moves` holds the engine's steps by field: a note's citation comes out after
// the text `before`, one in the text goes into a note without the text `remove`.
function plan_(ctx, fields, pending, prefs, edits, moves, source) {
  const tabId = ctx.tab;
  const requests = ctx.names.map(namedRangeId => ({ deleteNamedRange: { namedRangeId, tabsCriteria: { tabIds: [tabId] } } }));
  const create = [], anchors = [];
  const byId = new Map(edits.map(e => [e.id, e]));
  if (byId.size !== edits.length || edits.some(e => !fields.some(f => f.id === e.id && f.code === e.expect))) throw Error("actionDocumentChanged");
  let shift = 0;
  for (const f of fields) {
    const fresh = f.id === pending?.id, bibl = f.id === "bibl";
    const edit = byId.get(f.id);
    const move = moves[f.id];
    const note = move ? move.remove != null : !!f.note;
    const moving = !!move || fresh;
    // The space before a citation goes with it into a note.
    const from = f.from - (move?.remove?.length || 0);
    const start = from + shift;
    // `wrote` is what Ibis put in a note, to know it from what a person did.
    const anchor = { id: f.id, code: edit?.code ?? f.code, note, wrote: note ? f.wrote : undefined, from: start, to: f.to + shift };
    if (fresh && (!edit || edit.code_only)) throw Error("actionDocumentChanged");
    if (move || edit && !edit.code_only) {
      const paragraphs = edit && !edit.code_only ? edit.paragraphs : [runs_(ctx, f)];
      const value = paragraphs.map(runs => runs.map(r => r.text).join("")).join("\n");
      if (!value && (fresh || !bibl)) throw Error("nothingCited");
      const removing = !value;
      const width = f.to - from;
      let prefix = move?.before || "", suffix = "";
      const heads = [];
      for (const step of fresh ? pending.steps : []) {
        if (step.step === "paragraph-after" && ctx.plain[f.from] === "\n") prefix += "\n";
        if (step.step === "insert-text") prefix += step.text;
        if (step.step === "paragraph-before") {
          heads.push([start + prefix.length, step]);
          prefix += step.text + "\n";
        }
      }
      if (fresh && bibl && ctx.plain[f.from] !== "\n") suffix = "\n";
      if (note && !f.segment) {
        create.push({ createFootnote: { location: { tabId, index: from } } });
      }
      if (width && (!note || moving)) {
        const startIndex = start + Number(note);
        requests.push({ deleteContentRange: { range: { tabId, startIndex, endIndex: startIndex + width } } });
      }
      if (note) {
        anchor.wrote = value;
        // The new segment starts with a space and its mandatory final newline.
        const target = { tabId, segmentId: f.segment || { slot: create.length - 1 } };
        if (f.text && f.segment) requests.push({ deleteContentRange: {
          range: { ...target, startIndex: 1, endIndex: 1 + f.text.length } } });
        requests.push({ insertText: { location: { ...target, index: 1 }, text: value } });
        styleRuns_(requests, target, 1, paragraphs);
        anchor.to = start + 1;
        shift += 1 - width;
      } else {
        const text = prefix + value + suffix;
        if (text) requests.push({ insertText: { location: { tabId, index: start }, text } });
        anchor.from += prefix.length;
        anchor.to = anchor.from + value.length;
        for (const [index, step] of heads) paragraph_(requests, tabId, index, index + step.text.length + 1, -1 - step.style);
        if (bibl && value) paragraph_(requests, tabId, anchor.from, anchor.to, 0, edit.indent);
        if (prefix && !bibl) styleRuns_(requests, { tabId }, start, [[{ text: prefix }]]);
        styleRuns_(requests, { tabId }, anchor.from, paragraphs);
        shift += text.length - width;
      }
      if (removing) continue;
    }
    anchors.push(anchor);
  }
  if (!anchors.length && prefs) anchors.push({ id: "prefs", from: 1, to: 2 });
  for (const a of anchors) anchor_(requests, tabId, a, prefs, source);
  return { requests, create };
}

function commit_(ctx, { create, requests }) {
  function batch(changes, revision) {
    if (!revision) throw Error("actionDocumentChanged");
    return Docs.Documents.batchUpdate({ writeControl: { requiredRevisionId: revision }, requests: changes }, ctx.id);
  }
  let revision = ctx.revision, ids = null;
  try {
    // Docs allocates segment IDs. Stage only blank references in descending
    // order. No field data is touched until the single guarded content batch.
    if (create.length) {
      const result = batch(create.reverse(), revision);
      revision = result.writeControl.requiredRevisionId;
      ids = result.replies.reverse().map(r => r.createFootnote.footnoteId);
      for (const request of requests) {
        const op = request.insertText || request.updateTextStyle;
        const target = op?.location || op?.range;
        if (target?.segmentId?.slot != null) target.segmentId = ids[target.segmentId.slot];
      }
    }
    batch(requests, revision);
  } catch (failure) {
    if (!settled_(ctx, create, requests, ids, batch)) throw failure;
  }
  return true;
}

// After a failure the document itself says how far the change came, even when a
// reply was lost or somebody wrote in it meanwhile: all of it is in, or only
// the blank footnotes staged for it, which go.
function settled_(ctx, create, requests, ids, batch) {
  const now = context_(ctx.tab);
  const names = ({ body }) => new Set(Object.values(body.namedRanges || {}).flatMap(g => g.namedRanges.map(n => n.name)));
  const [earlier, there] = [names(ctx), names(now)];
  const planned = requests.flatMap(r => r.createNamedRange?.name ?? []);
  if (planned.some(name => !earlier.has(name)) && planned.every(name => there.has(name))) return true;
  const idOf = ref => ref.footnoteReference.footnoteId;
  const blank = ref => now.body.footnotes[idOf(ref)].content.every(l =>
    l.paragraph?.elements.every(e => e.textRun && !e.textRun.content.trim()));
  // Without the reply that named them, new notes are the staged ones only if
  // they stand exactly where those went. Somebody else's is never touched.
  const fresh = now.refs.filter(ref => ids ? ids.includes(idOf(ref)) : !ctx.body.footnotes?.[idOf(ref)]);
  const put = create.map(r => r.createFootnote.location.index).sort((a, b) => a - b).map((at, i) => at + i);
  const staged = fresh.filter(blank);
  if (staged.length && (ids || String(fresh.map(ref => ref.startIndex)) === String(put))) {
    batch(staged.reverse().map(({ startIndex, endIndex }) =>
      ({ deleteContentRange: { range: { tabId: ctx.tab, startIndex, endIndex } } })), now.revision);
  }
  return false;
}

// Another person may type meanwhile. What Ibis read has to stand, wherever it
// is now: every citation, its note's number and the text before it. The write itself is refused if anything moves after this.
function stands_(now, before) {
  const seen = ({ prefs, source, fields }) => JSON.stringify([prefs, source,
    fields.map(({ id, code, text, note, before, lead, wrote }) => [id, code, text, note, before, lead, wrote])]);
  return seen(now) === seen(before);
}

// The caret is where it was if all the text on one side of it is. With the
// text before it changed, the words right before the caret must stand nowhere
// else: the person may have typed them again.
function stays_(now, before) {
  if (!now || !before) return false;
  const facts = c => JSON.stringify([c.before, c.boundary, c.facts]);
  return facts(now) === facts(before) &&
    (now.above === before.above || now.below === before.below && now.lead === before.lead && !now.twice);
}

function applyEdits(before, pending, prefs, edits, moves) {
  const ctx = context_();
  if (ctx.id !== before.id || ctx.tab !== before.tab) return false;
  const now = snapshot_(ctx);
  if (!stands_(now, before)) return false;
  const { fields, cursor, source } = now;
  if (pending) {
    if (!stays_(cursor, before.cursor) || fields.some(f => f.id === pending.id) ||
        fields.some(f => f.from < cursor.index && cursor.index < f.to) ||
        pending.at !== fields.filter(f => f.to <= cursor.index).length) return false;
    fields.splice(pending.at, 0, { ...pending, from: cursor.index, to: cursor.index });
  }
  return commit_(ctx, plan_(ctx, fields, pending, prefs, edits, moves, source));
}

// Explicit Word import is the only time we bind fields to unmarked text.
// Require one exact match per result, in order, in the same story.
function attachWord(before, fields, prefs, edits, source) {
  const ctx = context_();
  if (ctx.id !== before.id || ctx.tab !== before.tab || ctx.revision !== before.revision ||
      snapshot_(ctx).prefs || !fields.length || fields.length !== edits.length) return false;
  let end = 1;
  for (const f of fields) {
    if (!f.text) return false;
    if (f.note) {
      const ref = ctx.refs[f.note - 1];
      if (!ref || f.id === "bibl") return false;
      const segment = ref.footnoteReference.footnoteId;
      const lines = ctx.body.footnotes[segment].content;
      if (lines.length !== 1 || !lines[0].paragraph?.elements.every(e => e.textRun) ||
          lines[0].paragraph.elements.map(e => e.textRun.content).join("") !== " " + f.text + "\n") return false;
      Object.assign(f, { segment, wrote: f.text, from: ref.startIndex, to: ref.endIndex });
    } else {
      const text = f.text.replaceAll("\r", "\n");
      const from = ctx.plain.indexOf(text, 1);
      if (from < 1 || from !== ctx.plain.lastIndexOf(text) || text.includes("\ufffc")) return false;
      const to = from + text.length;
      if (f.id === "bibl" ? (from > 1 && ctx.plain[from - 1] !== "\n") || ctx.plain[to] !== "\n" : text.includes("\n")) return false;
      Object.assign(f, { from, to });
    }
    if (f.from < end) return false;
    end = f.to;
  }
  return commit_(ctx, plan_(ctx, fields, null, prefs, edits, {}, source));
}
