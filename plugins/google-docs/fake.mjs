// SPDX-License-Identifier: MIT
// Apps Script stand-in shared by the field and packaged sidebar tests.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

class Text {
  constructor(parent, value) {
    this.parent = parent;
    this.value = value;
    this.styles = value.split("").map(() => ({}));
  }
  getType() { return "text"; }
  getParent() { return this.parent; }
  getText() { return this.value; }
  insertText(offset, value) {
    assert.ok(offset >= 0 && offset <= this.value.length);
    this.value = this.value.slice(0, offset) + value + this.value.slice(offset);
    this.styles.splice(offset, 0, ...value.split("").map(() => ({ ...this.styles[offset - 1] })));
    return this;
  }
  deleteText(from, end) {
    assert.ok(from >= 0 && end < this.value.length && from <= end);
    this.value = this.value.slice(0, from) + this.value.slice(end + 1);
    this.styles.splice(from, end + 1 - from);
    return this;
  }
  set(key, from, end, value) {
    assert.ok(from >= 0 && end < this.value.length && from <= end);
    for (let i = from; i <= end; i++) this.styles[i][key] = value;
    return this;
  }
  setLinkUrl(...args) { return this.set("link", ...args); }
  setItalic(...args) { return this.set("italic", ...args); }
  setBold(...args) { return this.set("bold", ...args); }
  setUnderline(...args) { return this.set("underline", ...args); }
  setTextAlignment(...args) { return this.set("alignment", ...args); }
}

class Paragraph {
  constructor(parent, value) { this.parent = parent; this.text = new Text(this, value); }
  getType() { return "paragraph"; }
  getParent() { return this.parent; }
  getText() { return this.text.value; }
  editAsText() { return this.text; }
  getNumChildren() { return 1; }
  getChild(i) { assert.equal(i, 0); return this.text; }
  asParagraph() { return this; }
  setHeading(value) { this.heading = value; return this; }
  setIndentStart(value) { this.start = value; return this; }
  setIndentFirstLine(value) { this.first = value; return this; }
  removeFromParent() { this.parent.lines.splice(this.parent.getChildIndex(this), 1); }
}

class Body {
  lines = [];
  getType() { return "body"; }
  getChild(i) { return this.lines[i]; }
  getChildIndex(p) { assert.ok(this.lines.includes(p)); return this.lines.indexOf(p); }
  insertParagraph(i, value) {
    const p = new Paragraph(this, value);
    this.lines.splice(i, 0, p);
    return p;
  }
}

class Range {
  parts = [];
  addElement(element, first, last) {
    assert.ok(first >= 0 && first <= last && last < element.value.length);
    this.parts.push({
      getElement: () => element, isPartial: () => true,
      getStartOffset: () => first, getEndOffsetInclusive: () => last,
    });
    return this;
  }
  build() { return this; }
  getRangeElements() { return this.parts; }
}

class Properties {
  values = {};
  getProperty(key) { return this.values[key] ?? null; }
  getProperties() { return { ...this.values }; }
  setProperty(key, value) { assert.ok(Buffer.byteLength(value) <= 9 * 1024); this.values[key] = value; }
  setProperties(values) { for (const [key, value] of Object.entries(values)) this.setProperty(key, value); }
  deleteProperty(key) { delete this.values[key]; }
}

export class FakeDoc {
  body = new Body();
  named = new Map();
  store = new Properties();
  user = new Properties();
  writes = 0;
  constructor(text = "", offset = text.length, source = readFileSync(new URL("Code.js", import.meta.url), "utf8")) {
    this.line = this.body.insertParagraph(0, text).editAsText();
    this.at(this.line, offset);
    this.context = vm.createContext({
      DocumentApp: {
        getActiveDocument: () => this,
        ElementType: { TEXT: "text", PARAGRAPH: "paragraph", BODY_SECTION: "body" },
        ParagraphHeading: { HEADING1: "heading1" },
        TextAlignment: { NORMAL: "normal", SUPERSCRIPT: "super", SUBSCRIPT: "sub" },
      },
      PropertiesService: { getDocumentProperties: () => this.store, getUserProperties: () => this.user },
      LockService: { getDocumentLock: () => ({ waitLock() {}, releaseLock() {} }) },
      Utilities: { newBlob: value => ({ getBytes: () => Buffer.from(value) }) },
    });
    vm.runInContext(source, this.context);
  }
  getActiveTab() { return this; }
  getId() { return "invented-tab"; }
  asDocumentTab() { return this; }
  getBody() { return this.body; }
  getCursor() { return this.cursor; }
  setCursor(position) { this.cursor = position; }
  newPosition(text, offset) { return { getElement: () => text, getOffset: () => offset }; }
  at(text, offset) { this.setCursor(this.newPosition(text, offset)); }
  newRange() { return new Range(); }
  getNamedRanges() { return [...this.named.values()]; }
  addNamedRange(name, range) {
    assert.ok(!this.named.has(name));
    this.named.set(name, { getName: () => name, getRange: () => range, remove: () => this.named.delete(name) });
  }
}
