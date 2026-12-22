// SPDX-License-Identifier: MIT
// Exercise the shipped Apps Script against the Docs v1 wire shape. A batch
// mutates a private copy and enters history only if every request succeeds.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

export class FakeDoc {
  id = "invented-doc";
  tab = "invented-tab";
  revision = 1;
  history = [];
  batches = [];
  writes = 0;
  constructor(text = "", offset = text.length, source = readFileSync(new URL("Code.js", import.meta.url), "utf8")) {
    this.data = { text: " " + text + "\n", names: {}, notes: {}, marks: {} };
    this.offset = offset;
    this.context = vm.createContext({
      DocumentApp: { getActiveDocument: () => this, ElementType: { TEXT: 1, PARAGRAPH: 2, BODY_SECTION: 3 } },
      Docs: { Documents: {
        get: () => this.get(),
        batchUpdate: (body, id) => this.batch(structuredClone(body), id),
      } },
      Utilities: {
        Charset: { UTF_8: "utf8" },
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
    const body = { getType: () => 3, getChildIndex: () => 0 };
    const p = { getType: () => 2, getChildIndex: () => 0, getParent: () => body };
    return { getElement: () => ({ getType: () => 1, getParent: () => p }), getOffset: () => this.offset };
  }
  get() {
    const { text, names, notes, marks } = this.data;
    let pos = 1;
    const content = text.slice(1, -1).split("\n").map(line => {
      const startIndex = pos;
      const elements = (line + "\n").split("").map(ch => {
        const at = pos++;
        return { startIndex: at, endIndex: pos, ...(marks[at] ?
          { footnoteReference: { footnoteId: marks[at] } } : { textRun: { content: ch } }) };
      });
      return { startIndex, endIndex: pos, paragraph: { elements } };
    });
    const footnotes = Object.fromEntries(Object.entries(notes).map(([id, content]) =>
      [id, { content: [{ paragraph: { elements: [{ textRun: { content } }] } }] }]));
    const namedRanges = Object.fromEntries(Object.entries(names).map(([id, range]) => [id, { namedRanges: [range] }]));
    return { documentId: this.id, revisionId: String(this.revision),
      tabs: [{ tabId: this.tab, documentTab: { body: { content }, footnotes, namedRanges } }] };
  }
  undo() {
    this.data = this.history.pop();
    this.revision++;
  }
  batch({ writeControl, requests }, id) {
    assert.equal(id, this.id);
    assert.equal(writeControl.requiredRevisionId, String(this.revision));
    const next = structuredClone(this.data);
    const replies = requests.map(request => {
      const [method, value] = Object.entries(request)[0];
      const at = value.location || value.range;
      if (at) assert.equal(at.tabId, this.tab);
      if (method === "deleteNamedRange") delete next.names[value.namedRangeId];
      else if (method === "createNamedRange") {
        assert.ok(value.name.length <= 256 && at.startIndex >= 1 && at.endIndex <= next.text.length);
        const namedRangeId = crypto.randomUUID();
        next.names[namedRangeId] = { namedRangeId, name: value.name, ranges: [at] };
      } else if (method === "updateParagraphStyle" || method === "updateTextStyle") {
        assert.ok(at.endIndex > at.startIndex);
      } else {
        assert.ok(["insertText", "deleteContentRange", "createFootnote"].includes(method));
        const start = at.index ?? at.startIndex, end = at.endIndex ?? start;
        const story = at.segmentId ? next.notes[at.segmentId] : next.text;
        assert.ok(start >= 1 && end < story.length);
        const insert = value.text ?? (method === "createFootnote" ? "\ufffc" : "");
        const result = story.slice(0, start) + insert + story.slice(end);
        if (at.segmentId) next.notes[at.segmentId] = result;
        else {
          next.text = result;
          const marks = {};
          for (const [key, note] of Object.entries(next.marks)) {
            if (+key < start) marks[key] = note;
            else if (+key >= end) marks[+key + start - end + insert.length] = note;
            else delete next.notes[note];
          }
          next.marks = marks;
          if (method === "createFootnote") {
            const footnoteId = crypto.randomUUID();
            marks[start] = footnoteId;
            next.notes[footnoteId] = " \n";
            return { createFootnote: { footnoteId } };
          }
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
