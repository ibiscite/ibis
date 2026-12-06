// SPDX-License-Identifier: MIT
// The add-in's document side against the real `ibis` command, with a stand-in
// for Word's object model: `IBIS=target/debug/ibis node --test plugins/word/office.test.mjs`.
// crates/ibis-cli/tests/word.rs runs it with the built command. Real Word
// is checked by hand (docs/testing.md).
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { promisify } from "node:util";
import { citations, citeClues, fields, findClues, run } from "./client.mjs";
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

async function lookup(params) {
  const { stdout } = await promisify(execFile)(process.env.IBIS || "ibis", [
    "call", "clues", "--file", library, "--params", JSON.stringify(params), "--json",
  ]);
  return JSON.parse(stdout).data;
}

// Word's object model, as far as office.mjs uses it. The main text is a list
// of fields and note references; the selection is a place in that list.
class Result {
  constructor(text) {
    this.runs = [{ text, font: {} }];
    this.indents = [];
  }
  get text() {
    return this.runs.map((run) => run.text).join("").replaceAll("\n", "\r");
  }
  load() {}
  compareLocationWith(range) {
    return relation(this.owner.story, this.owner, range.owner);
  }
  insertText(text, where) {
    const run = { text, font: {} };
    if (where === "Replace") this.runs = [run];
    else if (where === "End") this.runs.push(run);
    else throw new Error(`unexpected ${where}`);
    return this.part(run);
  }
  // Word for Windows puts text inserted after a run outside the field, so the
  // pieces offer no insertText of their own.
  part(run) {
    return { font: { set: (font) => Object.assign(run.font, font) } };
  }
  get paragraphs() {
    const count = this.text.split("\r").length;
    const indents = (this.indents = Array.from({ length: count }, () => [0, 0]));
    return {
      load() {},
      items: indents.map((indent) => ({
        set leftIndent(value) { indent[0] = value; },
        set firstLineIndent(value) { indent[1] = value; },
      })),
    };
  }
}

function relation(story, from, to) {
  const here = story.indexOf(from);
  const there = story.indexOf(to);
  return { value: here < there ? "Before" : here > there ? "After" : "Equal" };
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
  // Only fields of the main text are selected.
  select(mode) {
    assert.ok(mode === "Start" || mode === "End", mode);
    this.story.word.caret = this.story.indexOf(this) + (mode === "End" ? 1 : 0);
  }
}

// The range of what was just put in the main text, to put more after it.
function placed(story, item) {
  const after = (where, piece) => {
    assert.equal(where, "After");
    story.splice(story.indexOf(item) + 1, 0, piece);
    return placed(story, piece);
  };
  return {
    fields: { getFirst: () => item },
    insertText: (text, where) => after(where, new TextRange(story, text, (index) => story.word.noteAt(index))),
    insertOoxml: (xml, where) => after(where, made(story, xml)),
  };
}

// The main text is one paragraph: what comes before a place is the item just
// before it, and a space at the end of typed text is the space before the place.
function upTo(story, index) {
  const previous = story[index - 1];
  const text = previous ? previous.result?.text ?? previous.text ?? "\u0002" : "";
  const first = (where, piece) => {
    assert.equal(where, "End");
    story.splice(previous ? story.indexOf(previous) + 1 : 0, 0, piece);
    return placed(story, piece);
  };
  return {
    load() {},
    text,
    search(pattern) {
      assert.equal(pattern, " ");
      const trailing = previous instanceof TextRange && previous.text.endsWith(" ");
      return { load() {}, items: trailing ? [{ delete: () => { previous.text = previous.text.slice(0, -1); } }] : [] };
    },
    insertText: (words, where) => first(where, new TextRange(story, words, (at) => story.word.noteAt(at))),
    insertOoxml: (xml, where) => first(where, made(story, xml)),
  };
}

// Ibis makes each field from Open XML: one empty Addin field with a result.
const FIELD_XML = '<w:fldChar w:fldCharType="begin"/> ADDIN <w:fldChar w:fldCharType="separate"/><w:fldChar w:fldCharType="end"/>';
function made(story, xml) {
  const kinds = [...xml.matchAll(/w:fldCharType="(\w+)"/g)].map((match) => match[1]);
  assert.deepEqual(kinds, ["begin", "separate", "end"]);
  assert.match(xml, /> ADDIN </);
  return new Field(story);
}
const inserted = (field) => ({ fields: { getFirst: () => field } });

class TextRange {
  constructor(story, text, makeNote) {
    this.story = story;
    this.owner = this;
    this.text = text;
    this.makeNote = makeNote;
  }
  compareLocationWith(range) {
    return relation(this.story, this, range.owner);
  }
  insertOoxml(xml, where) {
    assert.ok(where === "Replace" || where === "After", where);
    const field = made(this.story, xml);
    this.story.splice(this.story.indexOf(this), where === "Replace" ? 1 : 0, ...(where === "After" ? [] : [field]));
    if (where === "After") this.story.splice(this.story.indexOf(this) + 1, 0, field);
    return inserted(field);
  }
  getRange(where) {
    assert.equal(where, "Start");
    return { insertFootnote: () => this.makeNote(this.story.indexOf(this)) };
  }
  delete() {
    this.story.splice(this.story.indexOf(this), 1);
  }
}

function storyBody(story) {
  return {
    load() {},
    get text() { return story.map((item) => item.result?.text ?? item.text ?? "\u0002").join(" "); },
    fields: { load() {}, get items() { return story.filter((item) => item instanceof Field); } },
    search(pattern, options) {
      return {
        load() {},
        get items() {
          return story.filter((item) => item instanceof TextRange && (options.matchWildcards
            ? /^\[cite:[^\[\]\r\n\v]+\]$/i.test(item.text)
            : item.text.toLowerCase() === pattern));
        },
      };
    },
    getRange: () => ({ insertOoxml: (xml, where) => {
      assert.equal(where, "Start");
      const field = made(story, xml);
      story.push(field);
      return inserted(field);
    } }),
  };
}

class Word {
  constructor() {
    this.main = [];
    Object.defineProperty(this.main, "word", { value: this });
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
          ...storyBody(word.main),
          get text() { return storyBody(word.main).text; },
          footnotes: { load() {}, get items() { return notes(); } },
          endnotes: { load() {}, items: [] },
        },
        // As in Word, a field or note made at the selection leaves the caret
        // in front of it until Ibis selects past it.
        getSelection: () => ({
          paragraphs: { getFirst: () => ({ load() {}, text: "", getRange: (where) => {
            assert.equal(where, "Start");
            return { expandTo: () => upTo(this.main, this.caret) };
          } }) },
          insertOoxml: (xml, where) => {
            assert.equal(where, "End");
            const field = made(this.main, xml);
            this.main.splice(this.caret, 0, field);
            field.select = (mode) => {
              assert.ok(mode === "Start" || mode === "End", mode);
              this.caret = this.main.indexOf(field) + (mode === "End" ? 1 : 0);
            };
            return inserted(field);
          },
          insertFootnote: () => this.noteAt(this.caret),
        }),
      },
    };
  }
  noteAt(index) {
    const note = { notes: [], delete: () => this.main.splice(this.main.indexOf(note), 1) };
    note.reference = {
      owner: note,
      compareLocationWith: (range) => relation(this.main, note, range.owner),
      select: (mode) => {
        assert.equal(mode, "End");
        this.caret = this.main.indexOf(note) + 1;
      },
      // Word takes what is put next to the mark into the mark, so the mark
      // offers no insertText of its own: Ibis puts text after what comes before it.
      getRange: (where) => ({ where }),
      paragraphs: { getFirst: () => ({ getRange: () => ({ expandTo: (end) => {
        assert.equal(end.where, "Start");
        return upTo(this.main, this.main.indexOf(note));
      } }) }) },
    };
    // A note's text starts with its reference mark, as in Word.
    note.body = { ...storyBody(note.notes), get text() { return `\u0002 ${storyBody(note.notes).text}`; } };
    this.main.splice(index, 0, note);
    return note;
  }
  type(text) {
    return this.place(new TextRange(this.main, text, (index) => this.noteAt(index)));
  }
  place(item) {
    this.main.splice(this.caret, 0, item);
    this.caret += 1;
    return item;
  }
  /** Every citation's text, a note's as `[n] text`. */
  texts() {
    let note = 0;
    return this.main.map((item) => item.notes
      ? `[${(note += 1)}] ${item.notes.map((part) => part.result?.text ?? part.text).join(" ")}`
      : item.result?.text ?? item.text);
  }
}

function confirm(found, indices) {
  return indices.map((index) => ({
    index,
    references: found.matches[index].references.map(({ candidates, locator }) => ({
      item: { by: "id", value: candidates[0].item },
      locator,
    })),
  }));
}

test("Find Clues previews matches and Cite All writes the confirmed fields in document order", async () => {
  const word = new Word();
  const doc = document(word.context);
  word.type("[cite: Vale lanterns, p. 7]");
  word.type("[cite: Vale lanterns]");
  word.type("[cite: leave this alone]");
  await run("insert", { style: "apa", key: "fen2023" }, doc, ibis);
  word.caret = word.main.length;
  word.type("[cite: Fen invented hills; Vale lanterns, p42]");
  const before = word.texts();
  const found = await findClues(doc, lookup);
  assert.deepEqual(word.texts(), before);
  assert.equal(found.matches[0].references[0].locator.value, "7");
  assert.equal(found.matches[3].references[1].locator.value, "42");
  assert.equal(found.matches[1].references[0].candidates.length, 1);
  assert.equal(found.matches[2].references[0].candidates.length, 0);
  const result = await citeClues(doc, found.scan, confirm(found, [0, 3]), async (request) => {
    assert.equal(request.app, "word");
    if (request.fields.length) assert.deepEqual(request.fields.map(({ id }) => id), ["clue-0", "b1", "clue-3"]);
    return ibis(request);
  }, "apa");
  assert.deepEqual(result.changed, []);
  assert.equal(word.texts()[1], "[cite: Vale lanterns]");
  assert.equal(word.texts()[2], "[cite: leave this alone]");
  const fields = (await doc.read()).fields;
  assert.deepEqual(fields.map(({ id }) => id), ["b1", "b2", "b3"]);
  assert.match(fields[0].text, /Vale.*7/);
  assert.match(fields[1].text, /Fen/);
  assert.deepEqual((await citations(doc)).map(({ items }) => items.map(({ locator }) => locator)), [["7"], [""], ["", "42"]]);
});

test("Cite All writes notes in order and can cite a clue inside an existing note", async () => {
  const word = new Word();
  const doc = document(word.context);
  word.type("[cite: Vale lanterns, p42]");
  const note = word.noteAt(1);
  note.notes.push(new TextRange(note.notes, "[cite: Fen invented hills]"));
  const found = await findClues(doc, lookup);
  await citeClues(doc, found.scan, confirm(found, [0, 1]), ibis, "chicago-notes-bibliography");
  assert.deepEqual((await doc.read()).fields.map(({ note }) => note), [1, 2]);
  assert.match(word.texts()[0], /Vale.*42/);
  assert.match(word.texts()[1], /Fen/);
});

test("Cite All leaves the document alone when a clue changes after Find Clues", async () => {
  const word = new Word();
  const doc = document(word.context);
  const clue = word.type("[cite: Vale lanterns]");
  const found = await findClues(doc, lookup);
  clue.text = "[cite: Fen invented hills]";
  await assert.rejects(citeClues(doc, found.scan, confirm(found, [0]), ibis, "apa"), /Find Clues again/);
  assert.deepEqual(word.texts(), ["[cite: Fen invented hills]"]);
});

test("the pane rewrites a selected field's page and fixes manual text using its embedded reference", async () => {
  const word = new Word();
  const doc = document(word.context);
  await run("insert", { style: "apa", key: "vale2024", page: "7" }, doc, ibis);
  const [original] = await citations(doc);
  assert.equal(original.edited, false);
  assert.equal(original.missing, false);
  const embeddedOnly = (params) => fields(process.env.IBIS || "ibis", [], params);
  await run("revise", { field: original.id, original, index: 0, page: "41" }, doc, embeddedOnly);
  assert.match(word.texts()[0], /41/);
  word.main[0].result.insertText("Edited by hand", "Replace");
  const [edited] = await citations(doc);
  assert.equal(edited.edited, true);
  await run("fix", { field: edited.id, original: edited }, doc, embeddedOnly);
  assert.match(word.texts()[0], /41/);
  assert.equal((await citations(doc))[0].edited, false);

  const field = word.main[0];
  const marker = field.code.indexOf("{");
  const data = JSON.parse(field.code.slice(marker));
  delete data.citationItems[0].itemData;
  field.code = field.code.slice(0, marker) + JSON.stringify(data);
  const [missing] = await citations(doc);
  assert.equal(missing.missing, true);
  assert.equal(missing.items[0].missing, true);
  const { clues } = await lookup({ clues: ["Fen invented hills"] });
  const replacement = clues[0].references[0].candidates[0].item;
  await run("revise", { field: missing.id, original: missing, index: 0, item: replacement, page: "2" }, doc, ibis);
  assert.match(word.texts()[0], /Fen.*2/);
  assert.equal((await citations(doc))[0].missing, false);
});

test("Save applies every edited page together and leaves them alone when a swap is refused", async () => {
  const word = new Word();
  const doc = document(word.context);
  word.type("[cite: Fen invented hills, p. 2; Vale lanterns, p. 7]");
  const found = await findClues(doc, lookup);
  await citeClues(doc, found.scan, confirm(found, [0]), ibis, "apa");
  const [original] = await citations(doc);
  const before = await doc.read();
  const replacement = found.matches[0].references[1].candidates[0].item;
  await assert.rejects(run("revise", {
    field: original.id, original, revisions: [
      { index: 0, page: "3" },
      { index: 1, item: { ...replacement, key: "record:missing" }, page: "8" },
    ],
  }, doc, ibis), /Ibis refused/);
  assert.deepEqual(await doc.read(), before);

  await run("revise", {
    field: original.id, original, revisions: [{ index: 0, page: "3" }, { index: 1, page: "8" }],
  }, doc, ibis);
  const [saved] = await citations(doc);
  assert.deepEqual(saved.items.map(({ locator }) => locator), ["3", "8"]);
  assert.match(saved.text, /Fen.*p\. 3.*Vale.*p\. 8/);
});

const apa = (word, command, values) => run(command, { style: "apa", ...values }, document(word.context), ibis);

test("the pane's selected style starts a new document and preserves its Zotero style", async () => {
  const word = new Word();
  const doc = document(word.context);
  await run("insert", { style: "chicago-notes-bibliography", defaultStyle: true, key: "fen2023" }, doc, ibis);
  await run("insert", { style: "apa", defaultStyle: true, key: "vale2024" }, doc, ibis);
  assert.match(word.texts()[0], /^\[1\] Rowan Fen/);
  assert.match(word.texts()[1], /^\[2\] Avery Vale/);
});

test("citations, a locator edit and a bibliography in Zotero's fields", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024", page: "7" });
  await apa(word, "insert", { key: "fen2023" });
  await apa(word, "bibliography", {});
  assert.deepEqual(word.texts().slice(0, 2), ["(Vale, 2024, p. 7)", "(Fen, 2023)"]);
  const [, , bibliography] = word.main;
  assert.match(bibliography.code, /^ ADDIN ZOTERO_BIBL /);
  assert.equal(bibliography.result.text.split("\r").length, 2);
  assert.deepEqual(bibliography.result.indents, [[36, -36], [36, -36]]);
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

test("a restyle moves citations into footnotes and back, as Zotero does", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "fen2023" });
  word.type("Lanterns light the way ");
  await apa(word, "insert", { key: "vale2024" });
  word.type("and clouds gather");
  await run("refresh", { style: "chicago-notes-bibliography" }, document(word.context), ibis);
  const texts = word.texts();
  assert.equal(texts.length, 4, texts.join(" | "));
  assert.match(texts[0], /^\[1\] Rowan Fen, “Clouds over Invented Hills,”/);
  // "the way (Vale, 2024)" becomes "the way¹", not "the way ¹".
  assert.equal(texts[1], "Lanterns light the way");
  assert.match(texts[2], /^\[2\] Avery Vale, Lanterns of the North/);
  await run("refresh", { style: "apa" }, document(word.context), ibis);
  // A citation first in its paragraph gets no space before it.
  assert.deepEqual(word.texts(), ["(Fen, 2023)", "Lanterns light the way", " ", "(Vale, 2024)", "and clouds gather"]);
  assert.ok(word.main.every((item) => !item.notes));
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

test("a field changed during the final Word read prevents every style edit", async () => {
  const word = new Word();
  const doc = document(word.context);
  await apa(word, "insert", { key: "vale2024" });
  await apa(word, "insert", { key: "fen2023" });
  const original = await doc.read();
  const manual = "An invented manual citation";
  const edited = {
    ...doc,
    apply(snapshot, answer) {
      word.main[1].result.insertText(manual, "Replace");
      return doc.apply(snapshot, answer);
    },
  };
  await assert.rejects(run("refresh", { style: "ieee" }, edited, ibis), /changed/);
  const now = await doc.read();
  assert.equal(now.prefs, original.prefs);
  assert.deepEqual(now.fields, [original.fields[0], { ...original.fields[1], text: manual }]);
});

test("a shifted bibliography placeholder cannot overwrite a citation", async () => {
  const word = new Word();
  const doc = document(word.context);
  await apa(word, "insert", { key: "vale2024" });
  const [citation] = (await doc.read()).fields;
  const shifted = {
    ...doc,
    async placeholder(code, footnote) {
      const id = await doc.placeholder(code, footnote);
      word.caret = 0;
      const added = word.context.document.getSelection().insertOoxml(FIELD_XML, "End").fields.getFirst();
      added.code = " PRINTDATE ";
      return id;
    },
  };
  await assert.rejects(run("bibliography", {}, shifted, ibis), /changed/);
  assert.deepEqual((await doc.read()).fields, [{ ...citation, id: "b2" }]);
});

test("a refused citation leaves text added to its placeholder", async () => {
  for (const style of ["apa", "chicago-notes-bibliography"]) {
    const word = new Word();
    const text = "An invented edit";
    const busy = async (params) => {
      if (params.fields.some((field) => field.set)) {
        const placeholder = word.main[0].notes?.[0] ?? word.main[0];
        placeholder.result.insertText(text, "Replace");
      }
      return ibis(params);
    };
    await assert.rejects(run("insert", { style, key: "absent" }, document(word.context), busy), /refused/);
    assert.deepEqual(word.texts(), [style === "apa" ? text : `[1] ${text}`]);
  }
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
      const own = word.context.document.getSelection().insertFootnote("").body.getRange("Start").insertOoxml(FIELD_XML, "Start").fields.getFirst();
      own.code = " PRINTDATE ";
      own.result.runs = [{ text: "Invented note.", font: {} }];
      word.caret = caret + 1;
    }
    return ibis(params);
  };
  await assert.rejects(notes({ key: "absent" }, meanwhile), /refused/);
  assert.deepEqual(word.texts(), ["[1] Invented note.", "[2] Avery Vale, Lanterns of the North (Imaginary Press, 2024), 7."]);
});
