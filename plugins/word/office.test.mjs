// SPDX-License-Identifier: MIT
// The add-in's document side against the real `ibis` command, with a stand-in
// for Word's object model: `IBIS=target/debug/ibis node --test plugins/word/office.test.mjs`.
// crates/ibis-cli/tests/word.rs runs it with the built command. Real Word
// is checked by hand (docs/testing.md).
import assert from "node:assert/strict";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { run } from "./client.mjs";
import { fields } from "./mac.mjs";
import { document } from "./office.mjs";

const LIBRARY = `@book{vale2024, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}, publisher = {Imaginary Press}}
@article{fen2023, author = {Fen, Rowan}, title = {Clouds over invented hills}, journal = {Journal of Made-up Weather}, year = {2023}, volume = {4}, pages = {1--9}}
`;
let folder;
let library;
before(async () => {
  folder = await mkdtemp(join(tmpdir(), "ibis-word-"));
  library = join(folder, "refs.bib");
  await writeFile(library, LIBRARY);
});
after(() => rm(folder, { recursive: true, force: true }));

function ibis(params) {
  return fields(process.env.IBIS || "ibis", ["--file", library], params);
}

// Word's object model, as far as office.mjs uses it. The main text is a list
// of fields and note references; the selection is a place in that list.
class Result {
  constructor(text) {
    this.runs = [{ text, font: {} }];
    this.indent = null;
  }
  get text() {
    return this.runs.map((run) => run.text).join("").replaceAll("\n", "\r");
  }
  load() {}
  compareLocationWith(range) {
    return { value: range.owner === this.owner ? "Equal" : "Before" };
  }
  insertText(text, where) {
    const run = { text, font: {} };
    if (where === "Replace") this.runs = [run];
    else throw new Error(`unexpected ${where}`);
    return this.part(run);
  }
  part(run) {
    return {
      font: { set: (font) => Object.assign(run.font, font) },
      insertText: (text, where) => {
        assert.equal(where, "After");
        const next = { text, font: {} };
        this.runs.splice(this.runs.indexOf(run) + 1, 0, next);
        return this.part(next);
      },
    };
  }
  get paragraphs() {
    const result = this;
    return {
      load() {},
      get items() {
        return [{ set leftIndent(value) { result.indent = [value, result.indent?.[1]]; }, set firstLineIndent(value) { result.indent = [result.indent?.[0], value]; } }];
      },
    };
  }
}

class Field {
  constructor(story) {
    this.story = story;
    this.code = "";
    this.result = new Result("");
    this.result.owner = this;
  }
  load() {}
  delete() {
    this.story.splice(this.story.indexOf(this), 1);
  }
}

class Word {
  constructor() {
    this.main = [];
    this.caret = 0;
    this.properties = [];
    const word = this;
    const property = (key, value) => ({ key, value, delete() { word.properties.splice(word.properties.indexOf(this), 1); } });
    const notes = () => this.main.filter((item) => item.notes);
    this.context = {
      sync: async () => {},
      document: {
        properties: {
          customProperties: {
            load() {},
            get items() { return [...word.properties]; },
            add(key, value) { word.properties.push(property(key, value)); },
          },
        },
        body: {
          fields: { load() {}, get items() { return word.main.filter((item) => item instanceof Field); } },
          footnotes: { load() {}, get items() { return notes(); } },
          endnotes: { load() {}, items: [] },
        },
        getSelection: () => ({
          insertField: (where, type) => {
            assert.deepEqual([where, type], ["End", "Addin"]);
            return this.place(new Field(this.main));
          },
          insertFootnote: () => {
            const note = { notes: [], delete: () => this.main.splice(this.main.indexOf(note), 1) };
            note.reference = {
              owner: note,
              compareLocationWith: (range) => {
                const [here, there] = [this.main.indexOf(note), this.main.indexOf(range.owner)];
                return { value: here < there ? "Before" : here > there ? "After" : "Equal" };
              },
            };
            note.body = {
              load() {},
              get text() { return note.notes.map((field) => field.result.text).join(""); },
              fields: { load() {}, get items() { return note.notes; } },
              getRange: () => ({ insertField: () => {
                const field = new Field(note.notes);
                note.notes.push(field);
                return field;
              } }),
            };
            this.place(note);
            return note;
          },
        }),
      },
    };
  }
  place(item) {
    this.main.splice(this.caret, 0, item);
    this.caret += 1;
    return item;
  }
  /** Every citation's text, a note's as `[n] text`. */
  texts() {
    let note = 0;
    return this.main.map((item) => (item.notes ? `[${(note += 1)}] ${item.notes[0].result.text}` : item.result.text));
  }
}

const apa = (word, command, values) => run(command, { style: "apa", ...values }, document(word.context), ibis);

test("citations, a locator edit and a bibliography in Zotero's fields", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024", page: "7" });
  await apa(word, "insert", { key: "fen2023" });
  await apa(word, "bibliography", {});
  assert.deepEqual(word.texts().slice(0, 2), ["(Vale, 2024, p. 7)", "(Fen, 2023)"]);
  const [, , bibliography] = word.main;
  assert.match(bibliography.code, /^ ADDIN ZOTERO_BIBL /);
  assert.equal(bibliography.result.text.split("\r").length, 2);
  assert.deepEqual(bibliography.result.indent, [36, -36]);
  const italic = bibliography.result.runs.filter((run) => run.font.italic).map((run) => run.text.trim());
  assert.ok(italic.includes("Lanterns of the North"), JSON.stringify(italic));
  assert.match(word.main[0].code, /^ ADDIN ZOTERO_ITEM CSL_CITATION \{"citationID"/);
  const prefs = word.properties.map((property) => property.key);
  assert.ok(prefs.length > 1 && prefs.every((key, index) => key === `ZOTERO_PREF_${index + 1}`), prefs.join());

  const id = JSON.parse(word.main[0].code.slice(" ADDIN ZOTERO_ITEM CSL_CITATION ".length)).citationID;
  await apa(word, "edit", { field: "b1", key: "vale2024", page: "41" });
  assert.equal(word.texts()[0], "(Vale, 2024, p. 41)");
  assert.equal(JSON.parse(word.main[0].code.slice(" ADDIN ZOTERO_ITEM CSL_CITATION ".length)).citationID, id);
  assert.deepEqual(await run("refresh", {}, document(word.context), ibis), { written: 0, changed: [], kept: [] });
});

test("a note style puts each citation in its own footnote, numbered in order", async () => {
  const word = new Word();
  const notes = (command, values) => run(command, { style: "chicago-notes-bibliography", ...values }, document(word.context), ibis);
  await notes("insert", { key: "fen2023", page: "3" });
  word.caret = 0;
  await notes("insert", { key: "vale2024", page: "7" });
  word.caret = word.main.length;
  await notes("insert", { key: "fen2023", page: "5" });
  assert.deepEqual(word.texts(), [
    "[1] Avery Vale, Lanterns of the North (Imaginary Press, 2024), 7.",
    "[2] Rowan Fen, “Clouds over Invented Hills,” Journal of Made-up Weather 4 (2023): 3.",
    "[3] Fen, “Clouds over Invented Hills,” 5.",
  ]);
});

test("a reference Ibis cannot find leaves no empty field or footnote", async () => {
  for (const style of ["apa", "chicago-notes-bibliography"]) {
    const word = new Word();
    await assert.rejects(run("insert", { style, key: "absent" }, document(word.context), ibis), /refused/);
    assert.deepEqual(word.main, [], style);
  }
});

test("a document changed while Ibis works is left as it is", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024" });
  const busy = async (params) => {
    if (params.fields.some((field) => field.set)) word.main[0].result.runs = [{ text: "(Vale, as I put it)", font: {} }];
    return ibis(params);
  };
  await assert.rejects(run("insert", { style: "apa", key: "fen2023" }, document(word.context), busy), /changed/);
  assert.deepEqual(word.texts(), ["(Vale, as I put it)"]);
});

test("a refused footnote takes away only its own note, wherever the notes moved", async () => {
  const word = new Word();
  const notes = (values, ask = ibis) => run("insert", { style: "chicago-notes-bibliography", ...values }, document(word.context), ask);
  await notes({ key: "vale2024", page: "7" });
  word.caret = 0;
  // The person adds a note of their own before Ibis's while Ibis is asked.
  const meanwhile = async (params) => {
    if (params.fields.some((field) => field.set)) {
      const caret = word.caret;
      word.caret = 0;
      const own = word.context.document.getSelection().insertFootnote("").body.getRange("Start").insertField();
      own.code = " PRINTDATE ";
      own.result.runs = [{ text: "Invented note.", font: {} }];
      word.caret = caret + 1;
    }
    return ibis(params);
  };
  await assert.rejects(notes({ key: "absent" }, meanwhile), /refused/);
  assert.deepEqual(word.texts(), ["[1] Invented note.", "[2] Avery Vale, Lanterns of the North (Imaginary Press, 2024), 7."]);
});
