// SPDX-License-Identifier: MIT
// Exercise the shipped Apps Script against the Docs v1 wire shape. A batch
// mutates a private copy and enters history only if every request succeeds.
// What ranges, notes, tables and stripped characters do here is what a real
// document did when asked through Docs v1 (December 2026).
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import vm from "node:vm";

/** What Ibis answers the sidebar that asks whether it is Ibis, and the pass both make. */
export function greeting({ nonce }, key = "invented") {
  const hash = text => createHash("sha256").update(text).digest("hex");
  const salt = hash("invented salt"), made = nonce + salt + hash(key);
  return { salt, proof: hash("ibis app " + made), pass: hash("ibis sidebar " + made) };
}

/** Docs' positions for a table's start, a row, a cell and a table's end. */
export const TABLE = "\u0010", ROW = "\u0011", CELL = "\u0012", END = "\u0013";
export const table = (...rows) => TABLE + rows.map(cells => ROW + cells.map(text => CELL + text + "\n").join("")).join("") + END;

const type = { TEXT: 1, PARAGRAPH: 2, BODY_SECTION: 3, LIST_ITEM: 4, EQUATION: 5, DATE: 6, FOOTNOTE: 7,
  TABLE: 8, TABLE_ROW: 9, TABLE_CELL: 10, FOOTNOTE_SECTION: 11, INLINE_IMAGE: 12 };

// Apps Script's own tree of the same text, as far as a caret needs it.
function node(kind, children = [], text = "") {
  const self = { getType: () => kind, getParent: () => self.parent ?? null, getChild: i => children[i],
    getChildIndex: child => children.indexOf(child), asText: () => self,
    getText: () => text || children.map(child => child.getText()).join([type.PARAGRAPH].includes(kind) ? "" : "\n") };
  for (const child of children) child.parent = self;
  return self;
}

export class FakeDoc {
  id = `invented-doc-${crypto.randomUUID()}`;
  tab = "invented-tab";
  revision = 1;
  history = [];
  batches = [];
  writes = 0;
  /** Where the caret is: in the first line, or `at` a position of the text or of the note `segment`. */
  at = null;
  segment = null;
  constructor(text = "", offset = text.length, source = readFileSync(new URL("Code.js", import.meta.url), "utf8")) {
    this.data = { text: " " + text + "\n", names: {}, notes: {}, marks: {}, styles: {} };
    this.offset = offset;
    this.context = vm.createContext({
      DocumentApp: { getActiveDocument: () => this, ElementType: type },
      Docs: { Documents: {
        get: () => this.get(),
        batchUpdate: (body, id) => this.batch(structuredClone(body), id),
      } },
      Utilities: {
        Charset: { UTF_8: "utf8" },
        DigestAlgorithm: { SHA_256: "sha256" },
        computeDigest: (algorithm, text, charset) => [...createHash(algorithm).update(text, charset).digest()],
        base64EncodeWebSafe: s => Buffer.from(s).toString("base64url"),
        base64DecodeWebSafe: s => Buffer.from(s, "base64url"),
        newBlob: bytes => ({ getDataAsString: () => bytes.toString() }),
      },
    });
    vm.runInContext(source, this.context);
  }
  get line() { return { value: this.data.text.slice(1).split("\n")[0] }; }
  getId() { return this.id; }
  getActiveTab() { return { getId: () => this.tab }; }
  getCursor() {
    if (this.offset == null) return null;
    const { documentTab } = this.get().tabs[0];
    if (this.segment && !documentTab.footnotes?.[this.segment]) return null;
    const content = this.segment ? documentTab.footnotes[this.segment].content : documentTab.body.content;
    const index = this.at ?? this.offset + 1;
    let caret = null;
    const block = l => {
      if (l.table) return node(type.TABLE, l.table.tableRows.map(row => node(type.TABLE_ROW, row.tableCells.map(cell =>
        node(type.TABLE_CELL, cell.content.map(block))))));
      const pieces = [];
      for (const e of l.paragraph.elements) {
        const at = e.startIndex ?? 0, text = e.textRun?.content.replace("\n", "");
        const last = pieces.at(-1);
        if (e.textRun && last?.text != null) last.text += text;
        else if (!e.textRun || text) pieces.push({ at, text, kind: e.textRun ? type.TEXT : e.footnoteReference ? type.FOOTNOTE : type.INLINE_IMAGE });
      }
      const children = pieces.map(({ kind, text }) => node(kind, [], text));
      const p = node(type.PARAGRAPH, children);
      if (index >= (l.startIndex ?? 0) && index < l.endIndex) {
        const i = pieces.findIndex(({ at, text }) => text != null && at <= index && index <= at + text.length);
        const child = pieces.findIndex(({ at }) => at >= index);
        caret = i < 0 ? { getElement: () => p, getOffset: () => child < 0 ? pieces.length : child }
          : { getElement: () => children[i], getOffset: () => index - pieces[i].at };
      }
      return p;
    };
    node(this.segment ? type.FOOTNOTE_SECTION : type.BODY_SECTION, content.filter(l => !l.sectionBreak).map(block));
    return caret;
  }
  get() {
    const { text, names, notes, marks } = this.data;
    const read = (story, from, marks = {}, segment = "") => {
      let pos = from;
      const position = at => at ? { startIndex: at } : {};
      const paragraph = () => {
        const startIndex = pos, elements = [];
        for (let ch; ch !== "\n";) {
          ch = story[pos];
          assert.ok(ch, "a paragraph without its end");
          const at = pos++;
          elements.push({ ...position(at), endIndex: pos, ...(marks[at] ?
            { footnoteReference: { footnoteId: marks[at] } } : ch === "\ufffc" ?
              { inlineObjectElement: {} } : { textRun: { content: ch, textStyle: this.data.styles[segment]?.[at],
              ...(from === 1 && this.raised?.includes(at) && { textStyle: { baselineOffset: "SUPERSCRIPT" } }) } }) });
        }
        return { ...position(startIndex), endIndex: pos, paragraph: { elements } };
      };
      const blocks = until => {
        const content = [];
        while (pos < story.length && !until.includes(story[pos])) {
          if (story[pos] !== TABLE) { content.push(paragraph()); continue; }
          const startIndex = pos++, tableRows = [];
          while (story[pos] === ROW) {
            pos++;
            const tableCells = [];
            while (story[pos] === CELL) { pos++; tableCells.push({ content: blocks([CELL, ROW, END]) }); }
            tableRows.push({ tableCells });
          }
          pos++;
          content.push({ startIndex, endIndex: pos, table: { tableRows } });
        }
        return content;
      };
      return blocks([]);
    };
    const footnotes = Object.fromEntries(Object.entries(notes).map(([id, said]) => [id, { content: read(said, 0, {}, id) }]));
    const namedRanges = Object.fromEntries(Object.entries(names).map(([id, range]) => [id, { namedRanges: [range] }]));
    return { documentId: this.id, revisionId: String(this.revision),
      tabs: [{ tabProperties: { tabId: this.tab }, documentTab: {
        body: { content: [{ endIndex: 1, sectionBreak: {} }, ...read(text, 1, marks)] }, footnotes, namedRanges } }] };
  }
  undo() {
    this.data = this.history.pop();
    this.revision++;
  }
  /** A person changes the text: ranges move, shrink and go as Docs has them do. */
  edit(start, end, insert = "", segment = null) {
    this.data = structuredClone(this.data);
    splice(this.data, start, end, insert, segment);
    this.revision++;
  }
  /** Cut or copied text comes back without its ranges and with new notes. */
  paste(at, text) { this.edit(at, at, text); }
  batch({ writeControl, requests }, id) {
    assert.equal(id, this.id);
    if (this.advance) {
      const change = this.advance;
      this.advance = null;
      change(this.data);
      this.revision++;
    }
    if (writeControl.requiredRevisionId !== String(this.revision)) throw Error("The required revision does not match");
    const next = structuredClone(this.data);
    const replies = requests.map(request => {
      const [method, value] = Object.entries(request)[0];
      const at = value.location || value.range;
      if (at) {
        assert.equal(at.tabId, this.tab);
        assert.ok(!("segmentId" in at) || typeof at.segmentId === "string");
      }
      const story = at?.segmentId ? next.notes[at.segmentId] : next.text;
      if (method === "deleteNamedRange") {
        assert.ok(next.names[value.namedRangeId], "no such range");
        delete next.names[value.namedRangeId];
      } else if (method === "createNamedRange") {
        assert.ok(value.name.length <= 256 && at.startIndex >= (at.segmentId ? 0 : 1) && at.startIndex < at.endIndex && at.endIndex <= story.length);
        const namedRangeId = crypto.randomUUID();
        const { segmentId, startIndex, endIndex } = at;
        next.names[namedRangeId] = { namedRangeId, name: value.name,
          ranges: [{ ...(segmentId && { segmentId }), ...(startIndex && { startIndex }), endIndex }] };
      } else if (method === "updateParagraphStyle" || method === "updateTextStyle") {
        assert.ok(at.endIndex > at.startIndex && at.endIndex <= story.length);
        if (value.textStyle) {
          const runs = next.styles[at.segmentId ?? ""] ??= [];
          for (let i = at.startIndex; i < at.endIndex; i++) runs[i] = value.textStyle;
        }
      } else {
        assert.ok(["insertText", "deleteContentRange", "createFootnote"].includes(method));
        const start = at.index ?? at.startIndex, end = at.endIndex ?? start;
        assert.ok(start >= (at.segmentId ? 0 : 1) && end < story.length);
        assert.ok(method !== "deleteContentRange" || end > start);
        const text = method === "createFootnote" ? "\ufffc"
          : (value.text ?? "").replace(/[\u0000-\u0008\u000c-\u001f\ue000-\uf8ff]/g, "");
        splice(next, start, end, text, at.segmentId);
        if (method === "createFootnote") {
          const footnoteId = crypto.randomUUID();
          next.marks[start] = footnoteId;
          next.notes[footnoteId] = " \n";
          return { createFootnote: { footnoteId } };
        }
      }
      if (this.reject === method) throw Error("denied");
      return {};
    });
    this.batches.push(requests);
    this.history.push(this.data);
    this.data = next;
    this.offset = this.line.value.length;
    return { replies, writeControl: { requiredRevisionId: String(++this.revision) } };
  }
}

function splice(data, start, end, insert, segment) {
  const story = segment ? data.notes[segment] : data.text;
  const key = segment ?? "";
  const runs = data.styles[key];
  if (runs) data.styles[key] = runs.slice(0, start).concat(Array(insert.length), runs.slice(end));
  const result = story.slice(0, start) + insert + story.slice(end);
  if (segment) data.notes[segment] = result;
  else {
    data.text = result;
    const marks = {};
    for (const [key, note] of Object.entries(data.marks)) {
      if (+key < start) marks[key] = note;
      else if (+key >= end) marks[+key + start - end + insert.length] = note;
      else {
        delete data.notes[note];
        delete data.styles[note];
        for (const [id, { ranges }] of Object.entries(data.names)) if (ranges?.[0].segmentId === note) delete data.names[id];
      }
    }
    data.marks = marks;
  }
  for (const [id, { ranges }] of Object.entries(data.names)) {
    const [range] = ranges ?? [];
    if (!range || (range.segmentId ?? null) !== (segment ?? null)) continue;
    // Text put at either edge of a range stays out of it.
    const from = range.startIndex ?? 0, to = range.endIndex, by = insert.length + start - end;
    range.startIndex = from >= end ? from + by : from >= start ? start + insert.length : from;
    range.endIndex = to <= start ? to : to > end || to === end && start === end ? to + by : start;
    if (range.startIndex >= range.endIndex) delete data.names[id];
  }
}

/** What google.script.run brings over: an object in a list loses what is null. */
export function bridged(value, listed = false) {
  if (Array.isArray(value)) return Array.from(value, v => bridged(v, true));
  if (!value || typeof value !== "object") return value;
  return Object.fromEntries(Object.entries(value).filter(([, v]) => v !== undefined && !(listed && v === null))
    .map(([k, v]) => [k, bridged(v, listed)]));
}

/** `kept` is what this browser still has from an earlier sidebar. */
export async function mountSidebar(html, doc, events, fetch, kept = new Map(), choose) {
  const script = {
    withSuccessHandler(resolve) {
      return { withFailureHandler(reject) {
        return new Proxy({}, { get: (_, name) => (...args) => {
          events.push(name);
          try {
            const result = bridged(doc.context[name](...args.map(v => bridged(v))));
            if (doc.loseReply && name === "applyEdits") reject(new Error("disconnected"));
            else resolve(result);
          }
          catch (error) { reject(error); }
        } });
      } };
    },
  };
  class Element {
    value = "";
    children = [];
    add(option) { this.append(option); }
    get options() { return this.children; }
    get childElementCount() { return this.children.length; }
    append(...items) { this.children.push(...items); }
    replaceChildren(...items) { this.children = items; }
    contains(item) { return this === item || this.children.some(child => child.contains?.(item)); }
    removeChild(item) { this.children.splice(this.children.indexOf(item), 1); }
    insertBefore(item, before) {
      if (item === before) return;
      if (this.children.includes(item)) this.removeChild(item);
      this.children.splice(before === null ? this.children.length : this.children.indexOf(before), 0, item);
    }
    setAttribute(name, value) { this[name] = value; }
    removeAttribute(name) { delete this[name]; }
    focus() { document.activeElement = this; }
    select() {}
    scrollIntoView() {}
  }
  const elements = Object.fromEntries([...html.matchAll(/ id="([\w-]+)"/g)].map(([, id]) => [id, new Element()]));
  // The frame is a different origin. The sidebar can exchange messages
  // with this window, but cannot see or operate its controls.
  let heard;
  function iframe() {
    const frame = new Element();
    const origin = "http://127.0.0.1:37478";
    const send = data => heard?.({origin,source:frame.contentWindow,data:{ibis:"picker",...data}});
    frame.contentWindow = {async postMessage(request, to) {
      if (to !== origin) throw Error("wrong recipient");
      send(await choose(request));
    }};
    queueMicrotask(() => send({ready:true}));
    return frame;
  }
  const main = { hidden: true };
  const document = {
    documentElement: {}, body: new Element(), getElementById: id => elements[id],
    createElement: tag => tag === "iframe" ? iframe() : new Element(), querySelector: () => main, querySelectorAll: () => [],
  };
  await vm.runInNewContext(html.split('<script type="module">')[1].split("</script>")[0], {
    document, google: { script: { run: script } }, crypto, performance, AbortController, TextEncoder, TextDecoderStream, setTimeout, clearTimeout,
    Option: class { constructor(title, value) { this.title = title; this.value = value; } },
    fetch,
    addEventListener(name, handler) { if (name === "message") heard = handler; },
    removeEventListener(name, handler) { if (heard === handler) heard = null; },
    localStorage: {
      getItem: name => kept.get(name) ?? null,
      setItem: (name, value) => kept.set(name, String(value)),
      removeItem: name => kept.delete(name),
    },
  });
  return { elements, main, document };
}
