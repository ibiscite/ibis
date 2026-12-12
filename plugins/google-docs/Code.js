// SPDX-License-Identifier: MIT
// Apps Script V8. The build supplies ibisWords_ from the Ibis catalogue.
function onInstall(e) { onOpen(e); }
function onOpen() {
  DocumentApp.getUi().createAddonMenu().addItem(ibisWords_.app, "showSidebar").addToUi();
}
function showSidebar() {
  DocumentApp.getUi().showSidebar(HtmlService.createHtmlOutputFromFile("sidebar").setTitle(ibisWords_.app));
}

function pairingToken() {
  return PropertiesService.getUserProperties().getProperty("ibis.token");
}
function savePairing(token) {
  if (!/^[a-f0-9]{64}$/.test(token)) throw Error("pairing");
  PropertiesService.getUserProperties().setProperty("ibis.token", token);
}

// The properties service is shared across tabs, named ranges are local to
// one tab. Never garbage-collect another tab's codes.
function context_() {
  const doc = DocumentApp.getActiveDocument();
  const active = doc.getActiveTab();
  const tab = active.asDocumentTab();
  const store = PropertiesService.getDocumentProperties();
  return { doc, tab, body: tab.getBody(), tabId: active.getId(), prefix: "ibis." + active.getId() + ".", store, props: store.getProperties() };
}

function position_(body, element, offset) {
  const text = element.getType() === DocumentApp.ElementType.TEXT;
  const p = text ? element.getParent() : element;
  if (p.getType() !== DocumentApp.ElementType.PARAGRAPH ||
      p.getParent().getType() !== DocumentApp.ElementType.BODY_SECTION ||
      p.getNumChildren() > 1 || (p.getNumChildren() && p.getChild(0).getType() !== DocumentApp.ElementType.TEXT)) {
    return null;
  }
  return { block: body.getChildIndex(p), offset: text || !offset ? offset : p.getText().length, text: p.getText() };
}

function span_(body, part) {
  const element = part.getElement();
  const pos = position_(body, element, part.isPartial() ? part.getStartOffset() : 0);
  if (!pos) throw Error("missing");
  const to = part.isPartial() ? part.getEndOffsetInclusive() + 1 : pos.text.length;
  return { block: pos.block, from: pos.offset, to, text: pos.text.slice(pos.offset, to), length: pos.text.length };
}

function snapshot_(ctx) {
  const { doc, tab, body, props, prefix } = ctx;
  const caret = doc.getCursor();
  const cursor = caret && position_(body, caret.getElement(), caret.getOffset());
  const pieces = [], chunks = new Map();
  for (const key of Object.keys(props).sort()) {
    if (!key.startsWith(prefix)) continue;
    const name = key.slice(prefix.length);
    if (/^ZOTERO_PREF_\d+$/.test(name)) pieces.push([name, props[key]]);
    const match = /^code\.([\w-]+)\.(\d+)$/.exec(name);
    if (match) {
      if (!chunks.has(match[1])) chunks.set(match[1], []);
      chunks.get(match[1]).push([Number(match[2]), props[key]]);
    }
  }
  const fields = [];
  ctx.ranges = new Map();
  ctx.empty = [];
  for (const named of tab.getNamedRanges()) {
    const match = /^ibis_([\w-]+)$/.exec(named.getName());
    if (!match) continue;
    const id = match[1];
    const parts = named.getRange().getRangeElements().map(part => span_(body, part));
    if (!parts.length || parts.every(p => !p.text)) {
      ctx.empty.push(named);
      continue;
    }
    const data = chunks.get(id);
    if (!data || ctx.ranges.has(id) || data.sort(([a], [b]) => a - b).some(([n], i) => n !== i)) throw Error("missing");
    const first = parts[0], last = parts[parts.length - 1];
    if (id === "bibl" ? parts.some((p, i) => p.block !== first.block + i || p.from || p.to !== p.length)
                     : parts.length !== 1) throw Error("missing");
    fields.push({ id, block: first.block, end: last.block, from: first.from, to: last.to,
      text: parts.map(p => p.text).join("\r"), code: data.map(([, value]) => value).join("") });
    ctx.ranges.set(id, named);
  }
  fields.sort((a, b) => a.block - b.block || a.from - b.from);
  for (let i = 1; i < fields.length; i++) {
    const a = fields[i - 1], b = fields[i];
    if (a.end > b.block || (a.end === b.block && a.to > b.from)) throw Error("missing");
  }
  return { tab: ctx.tabId, fields, pieces, cursor, orphans: [...chunks.keys()].filter(id => !ctx.ranges.has(id)) };
}

function readDocument() { return snapshot_(context_()); }

// Keep each chunk under 9 KiB even with four-byte Unicode characters.
function changes_(ctx, before, prefs, edits) {
  const changes = {}, obsolete = [];
  const replace = new Set([...before.orphans, ...edits.map(edit => edit.id)]);
  const { prefix, props } = ctx;
  for (const key of Object.keys(props)) {
    if (!key.startsWith(prefix)) continue;
    const name = key.slice(prefix.length);
    if ((prefs && /^ZOTERO_PREF_\d+$/.test(name)) || replace.has(/^code\.([\w-]+)\.\d+$/.exec(name)?.[1])) {
      obsolete.push(key);
    }
  }
  for (const [name, value] of prefs || []) changes[prefix + name] = value;
  for (const edit of edits) {
    if (edit.id === "bibl" && !edit.paragraphs.length && !edit.code_only) continue;
    const chars = Array.from(edit.code);
    for (let i = 0; i < chars.length; i += 2000) {
      changes[prefix + "code." + edit.id + "." + i / 2000] = chars.slice(i, i + 2000).join("");
    }
  }
  const final = Object.assign({}, props);
  for (const key of obsolete) delete final[key];
  Object.assign(final, changes);
  const bytes = Utilities.newBlob(Object.entries(final).flat().join("")).getBytes().length;
  if (bytes > 500 * 1024) throw Error("storage");
  return { changes, remove: obsolete.filter(key => !(key in changes)) };
}

function styled_(text, start, runs) {
  let at = start;
  for (const run of runs) {
    if (!run.text) continue;
    const end = at + run.text.length - 1;
    const alignment = DocumentApp.TextAlignment;
    text.setLinkUrl(at, end, null)
      .setItalic(at, end, !!run.italic).setBold(at, end, !!run.bold).setUnderline(at, end, !!run.underline)
      .setTextAlignment(at, end, run.script === "superscript" ? alignment.SUPERSCRIPT :
        run.script === "subscript" ? alignment.SUBSCRIPT : alignment.NORMAL);
    at = end + 1;
  }
  return at;
}

function bibliography_(ctx, field, edit, pending, cursor) {
  const { body, tab } = ctx;
  let block = field.block;
  if (pending) {
    if (!edit.paragraphs.length) throw Error("nothingCited");
    block = cursor.block + (cursor.offset > 0 ? 1 : 0);
    const prev = block && body.getChild(block - 1);
    if (!prev || prev.getType() !== DocumentApp.ElementType.PARAGRAPH || prev.asParagraph().getText() !== pending.heading) {
      body.insertParagraph(block++, pending.heading).setHeading(DocumentApp.ParagraphHeading.HEADING1);
    }
  }
  const range = tab.newRange();
  for (const runs of edit.paragraphs) {
    const line = runs.map(run => run.text).join("");
    const p = body.insertParagraph(block++, line);
    p.setIndentStart(edit.hanging_indent ? 36 : 0).setIndentFirstLine(0);
    const text = p.editAsText();
    styled_(text, 0, runs);
    range.addElement(text, 0, line.length - 1);
  }
  if (!pending) {
    for (let n = field.block; n <= field.end; n++) body.getChild(block).removeFromParent();
  }
  if (edit.paragraphs.length) tab.addNamedRange("ibis_bibl", range.build());
}

// Work from the bottom up. Re-anchor every citation on an affected line
// after all its replacements, so inserting at either boundary cannot extend
// a neighbour's range. Leave links and formatting outside the edits intact.
function write_(ctx, fields, pending, cursor, byId) {
  const { tab, body, doc, ranges } = ctx;
  let caret;
  for (let i = fields.length - 1; i >= 0;) {
    const field = fields[i];
    if (field.id === "bibl") {
      const edit = byId.get(field.id);
      if (edit && !edit.code_only) {
        ranges.get(field.id)?.remove();
        bibliography_(ctx, field, edit, pending?.id === field.id ? pending : null, cursor);
      }
      i--;
      continue;
    }
    const line = [];
    while (i >= 0 && fields[i].block === field.block && fields[i].id !== "bibl") line.push(fields[i--]);
    if (!line.some(f => byId.has(f.id) && !byId.get(f.id).code_only)) continue;
    const p = body.getChild(field.block).asParagraph();
    const text = p.editAsText();
    for (const f of line) ranges.get(f.id)?.remove();
    for (const f of line) {
      const edit = byId.get(f.id);
      if (!edit || edit.code_only) continue;
      const runs = edit.paragraphs[0];
      const value = runs.map(r => r.text).join("");
      const space = f.id === pending?.id && /[^\s([{]$/.test(cursor.text.slice(0, f.from)) ? " " : "";
      // Insert first so replacing the paragraph's entire text keeps a Text element.
      text.insertText(f.from, space + value);
      const end = f.from + space.length + value.length;
      if (f.to > f.from) text.deleteText(end, end + f.to - f.from - 1);
      f.delta = end - f.to;
      f.from += space.length;
      f.to = styled_(text, f.from, runs);
    }
    let shift = 0;
    for (const f of line.reverse()) {
      const start = f.from + shift, end = f.to + shift;
      tab.addNamedRange("ibis_" + f.id, tab.newRange().addElement(text, start, end - 1).build());
      if (f.id === pending?.id) caret = [text, end];
      shift += f.delta || 0;
    }
  }
  if (caret) doc.setCursor(tab.newPosition(caret[0], caret[1]));
}

function applyEdits(before, pending, prefs, edits) {
  const lock = LockService.getDocumentLock();
  lock.waitLock(10000);
  try {
    const ctx = context_();
    const now = snapshot_(ctx);
    // Apps Script can reorder object keys in arguments.
    const signature = s => JSON.stringify([s.tab, s.pieces, s.fields.map(f =>
      [f.id, f.block, f.end, f.from, f.to, f.code, f.text]), pending && [s.cursor?.block, s.cursor?.offset, s.cursor?.text]]);
    if (signature(now) !== signature(before)) return false;
    const { fields, cursor } = now;
    if (pending) {
      if (!cursor || !edits.some(edit => edit.id === pending.id)) return false;
      fields.splice(pending.at, 0, { id: pending.id, code: pending.code, block: cursor.block, from: cursor.offset, to: cursor.offset });
    }
    const byId = new Map(edits.map(edit => [edit.id, edit]));
    if (edits.some(edit => !fields.some(f => f.id === edit.id && f.code === edit.expect))) return false;
    const plan = changes_(ctx, now, prefs, edits);
    for (const empty of ctx.empty) empty.remove();
    write_(ctx, fields, pending, cursor, byId);
    for (const key of plan.remove) ctx.store.deleteProperty(key);
    if (Object.keys(plan.changes).length) ctx.store.setProperties(plan.changes);
    return true;
  } finally {
    lock.releaseLock();
  }
}
