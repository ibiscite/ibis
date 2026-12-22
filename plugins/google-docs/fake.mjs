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
  asText() { return this; }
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
  constructor(parent, value) {
    this.parent = parent;
    this.setText(value);
  }
  getType() { return "paragraph"; }
  getParent() { return this.parent; }
  getText() { return this.children.map(child => child.value).join(""); }
  setText(value) {
    this.text = new Text(this, value);
    this.children = [this.text];
    return this;
  }
  appendText(value) {
    const text = new Text(this, value);
    this.children.push(text);
    return text;
  }
  editAsText() {
    // Simulate Docs coalescing adjacent Text nodes when editing a line.
    for (const child of this.children.splice(1)) {
      this.text.value += child.value;
      this.text.styles.push(...child.styles);
    }
    return new Proxy(this.text, {});
  }
  getNumChildren() { return this.children.length; }
  getChild(i) { return this.children[i]; }
  getChildIndex(child) { assert.ok(this.children.includes(child)); return this.children.indexOf(child); }
  asParagraph() { return this; }
  setHeading(value) { this.heading = value; return this; }
  setIndentStart(value) { this.start = value; return this; }
  setIndentFirstLine(value) { this.first = value; return this; }
  removeFromParent() {
    const index = this.parent.getChildIndex(this);
    assert.ok(index + 1 < this.parent.getNumChildren());
    this.parent.lines.splice(index, 1);
  }
}

class Body {
  lines = [];
  getType() { return "body"; }
  getNumChildren() { return this.lines.length; }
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
    element.getParent().getChildIndex(element);
    const partial = first !== undefined;
    if (partial) assert.ok(first >= 0 && first <= last && last < element.value.length);
    this.parts.push({
      getElement: () => element, isPartial: () => partial,
      getStartOffset: () => first ?? -1, getEndOffsetInclusive: () => last ?? -1,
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
  writes = 0;
  constructor(text = "", offset = text.length, source = readFileSync(new URL("Code.js", import.meta.url), "utf8")) {
    this.line = this.body.insertParagraph(0, text).getChild(0);
    this.at(this.line, offset);
    this.context = vm.createContext({
      DocumentApp: {
        getActiveDocument: () => this,
        ElementType: { TEXT: "text", PARAGRAPH: "paragraph", BODY_SECTION: "body" },
        ParagraphHeading: { HEADING1: "heading1" },
        TextAlignment: { NORMAL: "normal", SUPERSCRIPT: "super", SUBSCRIPT: "sub" },
      },
      PropertiesService: { getDocumentProperties: () => this.store },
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

export async function mountSidebar(html, doc, events, fetch) {
  const script = {
    withSuccessHandler(resolve) {
      return { withFailureHandler(reject) {
        return new Proxy({}, { get: (_, name) => (...args) => {
          events.push(name);
          try {
            const result = structuredClone(doc.context[name](...structuredClone(args)));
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
    setAttribute(name, value) { this[name] = value; }
    removeAttribute(name) { delete this[name]; }
    focus() { document.activeElement = this; }
    select() {}
    scrollIntoView() {}
  }
  const elements = Object.fromEntries([...html.matchAll(/ id="(\w+)"/g)].map(([, id]) => [id, new Element()]));
  const main = { hidden: true };
  const document = {
    documentElement: {}, body: new Element(), getElementById: id => elements[id],
    createElement: () => new Element(), querySelector: () => main, querySelectorAll: () => [],
  };
  await vm.runInNewContext(html.split('<script type="module">')[1].split("</script>")[0], {
    document, google: { script: { run: script } }, crypto, performance, AbortController, TextDecoderStream, setTimeout, clearTimeout,
    Option: class { constructor(title, value) { this.title = title; this.value = value; } },
    fetch,
  });
  return { elements, main, document };
}
