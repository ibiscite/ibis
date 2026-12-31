// SPDX-License-Identifier: MIT
// The add-in's document side with a stand-in for Word's object model.
// crates/ibis-cli/tests/plugins.rs supplies the built command.
import "../test-profile.mjs";
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { promisify } from "node:util";
import { PLACEHOLDER, editText, typedWords, call, chosen, citations, citationsLost, citedRecords, citeClues, documentLanguage, documentOptions, documentStyle, fields, findClues, findTyped, repairTyped, run, stepping, survey, unlink, workKey } from "./client.mjs";
import { served } from "./served.mjs";
import { document as wordDocument, otherManagers, spaceAfter, textDocument } from "./office.mjs";
import { reviewCitations } from "./session.mjs";

const executable = process.env.IBIS;
assert.ok(executable, "Run cargo test --locked -p ibis --test all -- --exact plugins::word");
const BIBLIOGRAPHY = ' ADDIN ZOTERO_BIBL {"uncited":[],"omitted":[],"custom":[]} CSL_BIBLIOGRAPHY ';
const LIBRARY = `@book{vale2024, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}, publisher = {Imaginary Press}}
@article{fen2023, author = {Fen, Rowan}, title = {Clouds over invented hills}, journal = {Journal of Made-up Weather}, shortjournal = {J Made-up Weather}, year = {2023}, volume = {4}, pages = {1--9}, url = {https://example.org/clouds}}
@book{reed2025, author = {Reed, Robin}, title = {Invented Shores}, year = {2025}}
`;
let folder;
let library;
let engine;
let editor;
before(async () => {
  folder = await mkdtemp(join(tmpdir(), "ibis-word-"));
  library = join(folder, "refs.bib");
  await writeFile(library, LIBRARY);
  engine = served(executable, ["--file", library]);
  editor = await stepping(executable, ["--file", library]);
});
after(async () => {
  engine.close();
  await editor.close();
  await rm(folder, { recursive: true, force: true });
});

function ibis(params) {
  return engine.call("fields", params);
}

/** One step of a change, as the pane asks for it. */
const edit = (message) => editor.engine(message);

/** Something happens in Word while Ibis still thinks about the step `name`. */
const during = (name, happens) => async (message) => {
  const answer = await edit(message);
  if (answer.step?.do === name) happens();
  return answer;
};

const asked = new Map();

/** Ibis's own answer, asked for once: a test that repeats a change starts no new process each time. */
async function once(ask, params) {
  const question = `${ask.name} ${JSON.stringify(params)}`;
  if (!asked.has(question)) asked.set(question, await ask(params));
  return structuredClone(asked.get(question));
}
const planOnce = (request) => once(placement, request);

async function lookup(params) {
  const { stdout } = await promisify(execFile)(executable, [
    "call", "clues", "--file", library, "--params", JSON.stringify(params), "--json",
  ]);
  return JSON.parse(stdout).data;
}

const placement = (request) => engine.call("placement", request);
const document = (context, plan = placement) => wordDocument(context, plan, edit);

// One reference of a citation that is being changed, as the pane sends it.
const paged = (value) => ({ locator: { term: "page", value } });
const keeps = (index, page) => ({ kept: { index, was: {}, now: paged(page) } });
const swapped = (item, page) => ({ cite: { item: { by: "id", value: item }, ...paged(page) } });

// Word's object model, as far as office.mjs uses it. The main text is a list
// of fields and note references; the selection is a place in that list.
function runXml({ text, font }) {
  const properties = font?.bold ? "<w:rPr><w:b/></w:rPr>" : "";
  return `<w:r>${properties}<w:t>${text.replaceAll("&", "&amp;").replaceAll("<", "&lt;")}</w:t></w:r>`;
}

const partXml = (part) => part.look ?? (part.result ? part.result.runs.map(runXml).join("") : runXml(part));
const paragraphXml = (runs) => ({ value: `<w:document><w:body><w:p>${runs}</w:p></w:body></w:document>` });

// What Word exposes on a range, including hidden cross-reference bookmarks.
function protection(item) {
  const list = (items = []) => ({ load() { return this; }, items });
  return {
    getOoxml() {
      if (item.revised) return { value: "<w:rPrChange/>" };
      if (!item.result) return { value: "<w:r/>" };
      return paragraphXml(partXml(item));
    },
    getTrackedChanges: () => list(item.inserted || item.deleted || item.partly || item.revised ? [{}] : []),
    getBookmarks: (hidden) => ({ value: hidden && item.bookmark ? [item.bookmark] : [] }),
    // As in Word, where only the main text has comments.
    getComments() {
      if (Array.isArray(item) || (item.story && item.story !== item.story.word.main)) throw new Error("GeneralException");
      return list(item.comment ? [{}] : []);
    },
  };
}

class Result {
  constructor(text) {
    this.runs = [{ text, font: {} }];
    // Each paragraph's [left, first line] indent. A paragraph break copies
    // the format of the paragraph it splits, as in Word.
    this.indents = [[0, 0]];
    const runs = () => this.runs;
    this.font = {
      load() {},
      // Null where the runs differ, as in Word.
      get superscript() { return [...new Set(runs().map(({ font }) => Boolean(font.superscript)))].reduce((one, two) => one === two ? one : null); },
      set: (font) => { for (const run of runs()) Object.assign(run.font, font); },
    };
  }
  // The end of the field, and what stands between it and a caret after it.
  getRange(where) {
    assert.equal(where, "End");
    const { story } = this.owner;
    return { expandTo: ({ owner: { caret } }) => ({
      load() {},
      text: shown(story.slice(story.indexOf(this.owner) + 1, Math.ceil(caret))),
    }) };
  }
  get text() {
    return this.runs.map((run) => run.text).join("").replaceAll("\n", "\r");
  }
  load(names) {
    if (names === "hyperlink") this.hyperlink = this.owner.link ?? "";
  }
  compareLocationWith(range) {
    return relation(this.owner.story, this.owner, range.owner);
  }
  // The stand-in remembers what Ibis selected to show.
  select() {
    this.owner.story.word.selected = this.owner;
  }
  insertText(text, where) {
    const run = { text, font: {} };
    if (where === "Replace") {
      // Word loses an anchor or a link inside a result it replaces.
      delete this.owner.comment;
      delete this.owner.link;
      // Under Track Changes the old text stays beside the new.
      this.runs = [run, ...(this.owner.keeps() ? this.runs : [])];
      this.indents = [this.indents[0]];
    } else if (where === "End") this.runs.push(run);
    else throw new Error(`unexpected ${where}`);
    for (const _ of text.matchAll(/\n/g)) this.indents.push([...this.indents.at(-1)]);
    return this.part(run);
  }
  getReviewedText(version) {
    if (this.owner.partly) return { value: this.owner.partly[version] };
    return { value: this.owner[version === "Current" ? "deleted" : "inserted"] ? "" : this.text };
  }
  // Word for Windows puts text inserted after a run outside the field, so the
  // pieces offer no insertText of their own.
  part(run) {
    return { font: { set: (font) => Object.assign(run.font, font) } };
  }
  get paragraphs() {
    const paragraph = (indent) => ({
      load() {},
      style: "Normal",
      set leftIndent(value) { indent[0] = value; },
      set firstLineIndent(value) { indent[1] = value; },
      getPreviousOrNullObject: () => this.owner.story.word.titles?.at(-1) ?? { load() {}, isNullObject: true },
    });
    return { getFirst: () => paragraph(this.indents[0]), getLast: () => paragraph(this.indents.at(-1)) };
  }
}

function relation(story, from, to) {
  const here = from.caret ?? story.indexOf(from);
  const there = to.caret ?? story.indexOf(to);
  return { value: here < there ? "Before" : here > there ? "After" : "Equal" };
}

const tracks = (story) => story.word.context.document.changeTrackingMode !== "Off";

class Field {
  constructor(story) {
    this.story = story;
    this.code = "";
    this.result = new Result("");
    this.result.owner = this;
    Object.assign(this.result, protection(this));
    // Asked for notes inside a note, Word answers with that note itself.
    if (story !== story.word.main) this.result.footnotes = { load() { return this; }, items: [{}] };
    this.inserted = tracks(story);
  }
  load() {}
  // Whether Word keeps what a change replaces: not within the person's own tracked insertion.
  keeps() {
    return tracks(this.story) && !this.inserted;
  }
  delete() {
    if (this.keeps()) this.deleted = true;
    else this.story.splice(this.story.indexOf(this), 1);
  }
  // Word keeps the field's last result as plain text.
  unlink() {
    this.story.splice(this.story.indexOf(this), 1, new TextRange(this.story, this.result.text, (index) => this.story.word.noteAt(index)));
  }
  select(mode) {
    assert.ok(mode === "Start" || mode === "End", mode);
    const { word } = this.story;
    word.inNote = this.story === word.main ? null : this;
    if (!word.inNote) word.caret = this.story.indexOf(this) + (mode === "End" ? 1 : 0);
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
    ...protection(item),
    owner: item,
    load() {},
    get text() { return item.text; },
    delete: () => item.delete(),
    compareLocationWith: ({ owner }) => story.indexOf(item) + 1 === story.indexOf(owner)
      ? { value: "AdjacentBefore" } : relation(story, item, owner),
    fields: { getFirst: () => item },
    insertText: (text, where) => after(where, new TextRange(story, text, (index) => story.word.noteAt(index))),
    insertOoxml: (xml, where) => after(where, made(story, xml)),
  };
}

// The main text is one paragraph: what comes before a place is the text of
// every item before it, and a space at the end of typed text is the space before the place.
const shown = (items) => items.map((item) => item.result?.text ?? item.text ?? "\u0002").join("");
function upTo(story, index) {
  const previous = story[index - 1];
  const text = shown(story.slice(0, index));
  const first = (where, piece) => {
    assert.equal(where, "End");
    story.splice(previous ? story.indexOf(previous) + 1 : 0, 0, piece);
    return placed(story, piece);
  };
  return {
    load() {},
    text,
    fields: { load() {}, items: story.slice(0, index).filter((item) => item instanceof Field) },
    getReviewedText: (version) => ({ value: shown(story.slice(0, index).filter((item) => !item[version === "Original" ? "inserted" : "deleted"])) }),
    font: here(story.word.font).font,
    search(pattern) {
      assert.equal(pattern, " ");
      const trailing = previous instanceof TextRange && previous.text.endsWith(" ");
      const space = previous?.earlier ?? previous;
      return { load() {}, items: trailing ? [{
        ...protection(space), load() {}, text: " ",
        getRange: () => ({ compareLocationWith: (point) => ({
          value: space === previous && point.owner.caret === index - 0.5 ? "Equal" : "Before",
        }) }),
        delete: () => { space.text = space.text.replace(/ (?=[^ ]*$)/, ""); },
      }] : [] };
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
  const field = new Field(story);
  field.runs = [...xml.matchAll(/<w:r>(?:<w:rPr>(.*?)<\/w:rPr>)?<w:/g)].map((match) => match[1] ?? "");
  return field;
}
const inserted = (field) => ({ fields: { getFirst: () => field } });

const NORMAL = { name: "Aptos", size: 12, color: "#000000" };
const here = (font = NORMAL) => ({
  font: { load() {}, ...font },
  paragraphs: { getFirst: () => ({ load() {}, style: "Normal" }) },
});

class TextRange {
  constructor(story, text, makeNote) {
    Object.assign(this, here(story.word?.font));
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
    getRange: () => ({ get fields() { return storyBody(story).fields; }, insertOoxml: (xml, where) => {
      assert.equal(where, "Start");
      const field = made(story, xml);
      story.push(field);
      return inserted(field);
    } }),
  };
}

// The paragraphs of a main text typed with `word.paragraph`, each with what it holds now.
function lines(story) {
  const all = [...new Set(story.map(({ line }) => line))];
  return all.map((line) => {
    const parts = () => story.filter((item) => item.line === line);
    const text = (part) => part.result?.text ?? part.text;
    return {
      load() {},
      styleBuiltIn: "Normal",
      get text() { return parts().map(text).join(""); },
      getOoxml() {
        const runs = parts().map((part) => {
          part.reads = (part.reads ?? 0) + 1;
          return partXml(part);
        });
        return paragraphXml(runs.join(""));
      },
      search: (words, options) => {
        assert.deepEqual(options, { matchCase: true });
        return { load() {}, items: parts().flatMap((part) => found(part, text(part), words.replaceAll("^^", "^"))) };
      },
    };
  });
}

function found(part, text, words) {
  const ranges = [];
  for (let from = text.indexOf(words); from >= 0; from = text.indexOf(words, from + words.length)) {
    ranges.push({
      ...protection(part),
      getBookmarks: () => ({ value: part.bookmarks ?? [] }),
      getComments: () => ({ items: part.comments ?? [], load() { return this; } }),
      ...here(), load() {}, text: words, owner: part, compareLocationWith: (other) => relation(part.story, part, other.owner),
      // The field takes these words' place, and the text around them stays.
      insertOoxml(xml, where) {
        assert.equal(where, "Replace");
        const { story, line } = part;
        const field = Object.assign(made(story, xml), { line });
        // Another field may have split this text since it was read.
        const place = (part.from ?? 0) + from;
        const target = story.find((item) => item === part || (item.line === line && item.piece?.(place)));
        const start = place - (target.from ?? 0);
        const piece = (value, begin) => value && Object.assign(new TextRange(story, value), {
          line, from: begin, piece: (place) => place >= begin && place < begin + value.length,
        });
        const pieces = [piece(target.text.slice(0, start), target.from ?? 0), field,
          piece(target.text.slice(start + words.length), place + words.length)].filter(Boolean);
        story.splice(story.indexOf(target), 1, ...pieces);
        return inserted(field);
      },
    });
  }
  return ranges;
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
        changeTrackingMode: "Off",
        activeWindow: { load() {}, isActive: true },
        isReadOnly: false,
        protectionType: "NoProtection",
        load() {},
        getStyles: () => ({ getByNameOrNullObject: () => ({ load() {}, isNullObject: false, font: { load() {}, ...NORMAL } }) }),
        properties: {
          customProperties: {
            load() {},
            get items() { return [...word.properties]; },
            add(key, value) { word.properties.push(property(key, value)); },
          },
        },
        body: {
          ...storyBody(word.main),
          getContentControls: () => ({ load() {}, items: word.controls ?? [] }),
          get text() { return storyBody(word.main).text; },
          footnotes: { load() {}, get items() { return notes().map((note) => word.held(note)); } },
          // Body text, then each heading Ibis can place a citation under.
          paragraphs: {
            load() {},
            get items() {
              if (word.main.some(({ line }) => line)) return lines(word.main);
              return [{ styleBuiltIn: "Normal" }, ...word.main.filter((item) => item.heading).map((item) => ({
                styleBuiltIn: `Heading${item.heading}`,
                text: item.text,
                load() {},
                getRange: () => ({ compareLocationWith: (range) => relation(word.main, item, range.owner) }),
              }))];
            },
          },
          endnotes: { load() {}, items: [] },
        },
        // As in Word, a field or note made at the selection leaves the caret
        // in front of it until Ibis selects past it.
        getSelection: () => {
          const { caret, inNote } = this;
          if (inNote) return { insertOoxml: (xml, where) => {
            assert.equal(where, "End");
            const field = made(inNote.story, xml);
            inNote.story.splice(inNote.story.indexOf(inNote) + 1, 0, field);
            return inserted(field);
          } };
          const selection = {
          font: here().font,
          parentBody: { load() {}, type: word.storyType ?? "MainDoc" },
          expandTo: () => ({ ...protection(word.main[caret]), inlinePictures: { load() {}, items: [] } }),
          owner: { caret: caret - 0.5 },
          compareLocationWith(other) { return relation(word.main, this.owner, other.owner); },
          paragraphs: { getFirst: () => ({ load() {}, text: "", style: "Normal", styleBuiltIn: "Normal", getRange: (where) => {
            assert.equal(where, "Start");
            return { ...selection, expandTo: () => upTo(this.main, caret) };
          },
          // Text comes before the caret's empty paragraph, so a new bibliography gets a blank line and a heading.
          getPreviousOrNullObject: () => ({ load() {}, isNullObject: false, text: "Body text.", styleBuiltIn: "Normal", ...word.before }),
          getNextOrNullObject: () => ({ load() {}, isNullObject: true }),
          insertParagraph: (text, where) => this.title(text, where) }) },
          getRange: (where) => ({
            ...selection, where, owner: { caret: caret - 0.5 },
            insertFootnote: () => this.held(this.noteAt(caret), true),
            parentBody: { load() {}, type: word.storyType ?? "MainDoc" },
            compareLocationWith(other) { return relation(word.main, this.owner, other.owner); },
          }),
          // A space typed at the caret, which the new field then follows.
          insertText: (text, where) => {
            assert.equal(where, "End");
            const space = this.type(text);
            return {
              load() {},
              get text() { return space.text; },
              insertOoxml: (xml, after) => {
                assert.equal(after, "After");
                return selection.insertOoxml(xml, "End");
              },
              delete: () => space.delete(),
              // The caret is already after it.
              select: (mode) => assert.equal(mode, "End"),
            };
          },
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
          insertFootnote: () => this.held(this.noteAt(this.caret), true),
        }; return selection; },
      },
    };
  }
  // Word for Windows widens a handle that is kept: a new note's text takes in
  // the notes put in before it, and deleting an old note takes the citation
  // put next to its mark since.
  held(note, made = false) {
    const { main } = this;
    const beside = main[main.indexOf(note) - 1];
    const upToHere = () => main.slice(0, main.indexOf(note) + 1).filter((item) => item.notes);
    const handle = Object.create(note, { delete: { value: () => {
      const now = main[main.indexOf(note) - 1];
      if (now !== beside && now instanceof Field) main.splice(main.indexOf(now), 1);
      note.delete();
    } } });
    if (made) Object.defineProperty(handle, "body", { get: () => Object.create(note.body, {
      text: { get: () => upToHere().map(({ body }) => body.text).join("\r") },
      getRange: { value: (where) => {
        const range = note.body.getRange(where);
        return Object.defineProperty(range, "fields", { value: { load() {}, get items() { return upToHere().flatMap(({ body }) => body.fields.items); } } });
      } },
    }) });
    return handle;
  }
  noteAt(index) {
    const note = { notes: Object.assign([], { word: this }), inserted: tracks(this.main), delete: () => {
      if (tracks(this.main) && !note.inserted) note.deleted = true;
      else this.main.splice(this.main.indexOf(note), 1);
    } };
    note.reference = {
      ...protection(note),
      load() {}, text: "\u0002",
      getReviewedText: (version) => ({ value: note[version === "Original" ? "inserted" : "deleted"] ? "" : "\u0002" }),
      owner: note,
      select: (mode = "Select") => {
        if (mode === "Select") {
          this.selected = note;
          return;
        }
        assert.equal(mode, "End");
        this.caret = this.main.indexOf(note) + 1;
      },
      compareLocationWith: (range) => relation(this.main, note, range.owner),
      // Word takes what is put next to the mark into the mark, so the mark
      // offers no insertText of its own: Ibis puts text after what comes before it.
      getRange: (where) => ({ where, owner: { caret: this.main.indexOf(note) - 0.5 } }),
      paragraphs: { getFirst: () => ({ getRange: () => ({ expandTo: (end) => {
        assert.equal(end.where, "Start");
        return upTo(this.main, this.main.indexOf(note));
      } }) }) },
    };
    // A note's text starts with its reference mark, as in Word.
    note.body = { ...storyBody(note.notes), inlinePictures: { load() {}, items: [] }, get text() { return `\u0002 ${storyBody(note.notes).text}`; } };
    const range = note.body.getRange;
    note.body.getRange = (where) => ({ ...range(where), ...protection(note.notes) });
    note.body.tables = { load() {}, items: [] };
    this.main.splice(index, 0, note);
    return note;
  }
  type(text) {
    return this.place(new TextRange(this.main, text, (index) => this.noteAt(index)));
  }
  /** A paragraph with more than one thing in it. */
  paragraph(text) {
    return Object.assign(this.type(text), { line: {} });
  }
  heading(text, level) {
    return this.place({ text, heading: level });
  }
  /** A paragraph put before the bibliography's: kept apart, in the order it reads. */
  title(text, where) {
    assert.equal(where, "Before");
    this.titles ??= [];
    const paragraph = {
      text,
      styleBuiltIn: "Normal",
      load() {},
      isNullObject: false,
      getRange: () => ({ ...protection(paragraph), insertText: (words) => { paragraph.text = words; } }),
      insertParagraph: (before, at) => {
        const made = this.title(before, at);
        this.titles.splice(this.titles.indexOf(made), 1);
        this.titles.splice(this.titles.indexOf(paragraph), 0, made);
        return made;
      },
      delete: () => this.titles.splice(this.titles.indexOf(paragraph), 1),
    };
    this.titles.push(paragraph);
    return paragraph;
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

test("Find Placeholders previews matches and Cite All writes the confirmed fields in document order", async () => {
  const word = new Word();
  const doc = document(word.context);
  word.type("[cite: Vale lanterns, p. 7]");
  word.type("[cite: Vale lanterns]");
  word.type("[cite: leave this alone]");
  await run("insert", { style: "apa", key: "fen2023" }, doc, edit);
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
    const writes = request.fields.some(({ set }) => set);
    assert.deepEqual(request.fields.map(({ id }) => id), writes ? ["clue-0", "b1", "clue-3"] : ["b1"]);
    return ibis(request);
  }, "apa");
  assert.equal(result.written, 2);
  assert.equal(word.texts()[1], "[cite: Vale lanterns]");
  assert.equal(word.texts()[2], "[cite: leave this alone]");
  const fields = (await doc.read()).fields;
  assert.deepEqual(fields.map(({ id }) => id), ["b1", "b2", "b3"]);
  assert.match(fields[0].text, /Vale.*7/);
  assert.match(fields[1].text, /Fen/);
  assert.deepEqual((await citations(doc)).map(({ items }) => items.map(({ locator }) => locator)), [["7"], [""], ["", "42"]]);
});

test("Undo takes the new note with the field and leaves the author's words exactly", async () => {
  for (const endnote of [false, true]) for (const extra of ["", "Words.", "  More", " "]) {
    const word = new Word();
    const doc = document(word.context);
    await run("insert", { style: "chicago-notes-bibliography", key: "fen2023" }, doc, edit);
    const note = word.main.find(item => item.notes);
    assert.equal(note.body.text, "\u0002 " + note.notes[0].result.text);
    if (endnote) {
      const body = word.context.document.body;
      body.endnotes = body.footnotes;
      body.footnotes = { load() {}, items: [] };
    }
    if (extra) note.notes.push(new TextRange(note.notes, extra));
    await run("undo", {}, doc, edit);
    assert.equal((await doc.read()).fields.length, 0);
    assert.deepEqual(word.main.map(item => item.body.text), extra ? ["\u0002 " + extra] : []);
  }
});

test("Undo of a filled clue puts the exact words back among a colleague's edits", async () => {
  const word = new Word();
  const doc = document(word.context);
  word.type("[cite: Vale lanterns, p42]");
  const found = await findClues(doc, lookup);
  await citeClues(doc, found.scan, confirm(found, [0]), ibis, "apa");
  assert.equal((await doc.read()).fields.length, 1);
  word.caret = word.main.length;
  word.type(" New words.");
  await run("undo", {}, doc, edit);
  assert.deepEqual(word.texts(), ["[cite: Vale lanterns, p42]", " New words."]);
  assert.equal((await doc.read()).fields.length, 0);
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

test("Cite All leaves the document alone when a clue changes after Find Placeholders", async () => {
  const word = new Word();
  const doc = document(word.context);
  const clue = word.type("[cite: Vale lanterns]");
  const found = await findClues(doc, lookup);
  clue.text = "[cite: Fen invented hills]";
  await assert.rejects(citeClues(doc, found.scan, confirm(found, [0]), ibis, "apa"), /Find Placeholders again/);
  assert.deepEqual(word.texts(), ["[cite: Fen invented hills]"]);
});

test("the pane edits the field at the caret and leaves its rich result to Word until Restore", async (t) => {
  const word = new Word();
  const doc = document(word.context);
  await run("insert", { style: "apa", key: "vale2024", page: "7" }, doc, edit);
  const [original] = await citations(doc);
  const field = word.main[0];
  for (const value of ["AdjacentAfter", "OverlapsBefore", "Contains", "Equal"]) {
    field.result.compareLocationWith = () => ({ value });
    const { caret } = await survey(doc);
    assert.equal(caret, ["Contains", "Equal"].includes(value) ? original.id : null);
  }
  delete field.result.compareLocationWith;
  const { engine: embeddedOnly, close } = await stepping(executable, []);
  t.after(close);
  await run("revise", { field: original.id, original, references: [keeps(0, "41")] }, doc, embeddedOnly);
  assert.match(word.texts()[0], /41/);
  word.main[0].result.insertText("Edited by hand", "Replace");
  const [edited] = await citations(doc);
  const runs = field.result.runs;
  await run("keep", { field: edited.id, original: edited }, doc, embeddedOnly);
  assert.equal(field.result.runs, runs);
  await assert.rejects(run("restore", { field: edited.id, original: edited }, doc, embeddedOnly), { word: "actionCitationChanged" });
  const [kept] = await citations(doc);
  await run("restore", { field: kept.id, original: kept }, doc, embeddedOnly);
  assert.match(word.texts()[0], /41/);

  // Word undoes the batch. The pane rereads that state and never replays it.
  const restored = (await citations(doc))[0];
  field.code = kept.code;
  field.result.runs = runs;
  const [undone] = (await survey(doc)).citations;
  assert.equal(undone.text, edited.text);
  assert.equal(undone.code, kept.code);
  field.code = restored.code;
  field.result.insertText(restored.text, "Replace");
  const marker = field.code.indexOf("{");
  const data = JSON.parse(field.code.slice(marker));
  delete data.citationItems[0].itemData;
  field.code = field.code.slice(0, marker) + JSON.stringify(data);
  const [missing] = await citations(doc);
  assert.equal(missing.items[0].missing, true);
  const { clues } = await lookup({ clues: ["Fen invented hills"] });
  const replacement = clues[0].references[0].candidates[0].item;
  await run("revise", {
    field: missing.id, original: missing, references: [swapped(replacement, "2")],
  }, doc, edit);
  assert.match(word.texts()[0], /Fen.*2/);
});

test("Update Citation applies every edited page together and leaves them alone when a swap is refused", async () => {
  const word = new Word();
  const doc = document(word.context);
  word.type("[cite: Fen invented hills, p. 2; Vale lanterns, p. 7]");
  const found = await findClues(doc, lookup);
  await citeClues(doc, found.scan, confirm(found, [0]), ibis, "apa");
  const [original] = await citations(doc);
  const before = await doc.read();
  const replacement = found.matches[0].references[1].candidates[0].item;
  await assert.rejects(run("revise", {
    field: original.id, original, references: [
      keeps(0, "3"),
      swapped({ ...replacement, key: "record:missing" }, "8"),
    ],
  }, doc, edit), /Ibis refused/);
  assert.deepEqual(await doc.read(), before);

  await run("revise", {
    field: original.id, original, references: [keeps(0, "3"), keeps(1, "8")],
  }, doc, edit);
  const [saved] = await citations(doc);
  assert.deepEqual(saved.items.map(({ locator }) => locator), ["3", "8"]);
  assert.match(saved.text, /Fen.*p\. 3.*Vale.*p\. 8/);
});

const TYPED = `@article{fen2021, author = {Fen, Tavi}, title = {Invented harbours}, journal = {Journal of Invented Places}, year = {2021}}
@article{vale2019, author = {Vale, Mira and Ito, Kei}, title = {Estuary lanterns}, journal = {Journal of Invented Places}, year = {2019}}
@article{moss2020x, author = {Moss, Tern}, title = {Invented mirrors}, journal = {Journal of Invented Places}, year = {2020}}
@article{moss2020y, author = {Moss, Tern}, title = {Invented lanterns}, journal = {Journal of Invented Places}, year = {2020}}
@article{orr2016, author = {Orr, Lin and Dale, Ana}, title = {River walls}, journal = {Journal of Invented Places}, year = {2016}}
`;
const TYPED_LIST = [
  "References",
  "Fen, T. (2021). Invented harbours. Journal of Invented Places.",
  "Harrow, J. (2018). A paper nobody has. Journal of Invented Places.",
  "Moss, T. (2020a). Invented lanterns. Journal of Invented Places.",
  "Moss, T. (2020b). Invented mirrors. Journal of Invented Places.",
  "Orr, L., & Dale, A. (2016). River walls. Journal of Invented Places.",
  "Vale, M., & Ito, K. (2019). Estuary lanterns. Journal of Invented Places.",
];

/** A document whose citations are only text, with a library that has all but Harrow. */
async function typedDocument(t, body, library = TYPED, list = TYPED_LIST) {
  const file = join(folder, "typed.bib");
  await writeFile(file, library);
  const typed = served(executable, ["--file", file]);
  const { engine: edit, close } = await stepping(executable, ["--file", file]);
  t.after(() => Promise.all([typed.close(), close()]));
  const word = new Word();
  for (const text of [...body, ...list]) word.paragraph(text);
  const doc = wordDocument(word.context, placement, edit);
  const ask = (params) => typed.call("fields", params);
  const find = () => findTyped(doc, (params) => typed.call("typed-citations", params), ask, "apa");
  const paragraphs = () => word.context.document.body.paragraphs.items.slice(0, body.length).map(({ text }) => text);
  return { word, doc, ask, edit, find, paragraphs, engine: typed };
}

test("Find Citations ticks what the document's own list settles, and Repair writes the same words again", async (t) => {
  const body = [
    "Harbours grow (Fen, 2021, p. 4) and shine (see Vale & Ito, 2019; Fen, 2021).",
    "Fen (2021) counts lamps, and (Moss, 2020a) and (Moss, 2020b) mirrors (Harrow, 2018).",
    "Walls (Orr et al., 2016) stand (Fen, 2021, p. 4).",
  ];
  const { word, doc, ask, find, paragraphs } = await typedDocument(t, body);
  const { scan, typed } = await find();
  assert.deepEqual(paragraphs(), body);
  assert.deepEqual(typed.map(({ text, sure }) => [text, sure]), [
    ["(Fen, 2021, p. 4)", true], ["(see Vale & Ito, 2019; Fen, 2021)", false],
    ["Fen (2021)", false], ["(Moss, 2020a)", true], ["(Moss, 2020b)", true], ["(Harrow, 2018)", false],
    ["(Orr et al., 2016)", false], ["(Fen, 2021, p. 4)", true],
  ]);
  // The style would reorder the group. An incomplete byline already needs review.
  assert.deepEqual(typed.filter(({ says }) => says).map(({ says }) => says.replaceAll("\u00a0", " ")),
    ["(Fen, 2021; see Vale & Ito, 2019)"]);

  const take = (citation) => citation.sure || citation.text === "Fen (2021)";
  const sure = typed.filter(take).map((citation) => ({ ...chosen(citation), says: citation.cite }));
  assert.deepEqual(await repairTyped(doc, scan, sure, ask, "apa"), { repaired: 5 });
  assert.deepEqual(paragraphs().map((text) => text.replaceAll("\u00a0", " ")), body);
  const live = await citations(doc);
  assert.deepEqual(live.map(({ text }) => text.replaceAll("\u00a0", " ")), ["(Fen, 2021, p. 4)", "(2021)", "(Moss, 2020a)", "(Moss, 2020b)", "(Fen, 2021, p. 4)"]);
  assert.deepEqual(live.map(({ items }) => items[0].csl.title), [
    "Invented harbours", "Invented harbours", "Invented lanterns", "Invented mirrors", "Invented harbours",
  ]);

  // What is live now is no longer offered, and the rest is found where it is now.
  const rest = await find();
  assert.deepEqual(rest.typed.map(({ text, sure }) => [text, sure]), typed.filter((row) => !take(row)).map(({ text }) => [text, false]));
  await assert.rejects(repairTyped(doc, scan, sure, ask, "apa"), { word: "actionTypedChanged" });
});

test("a rejected stdio frame reports an error even when the server could not read its id", async (t) => {
  const { engine } = await typedDocument(t, []);
  const paragraphs = ["x".repeat(1024 * 1024)];
  await assert.rejects(engine.call("typed-citations", { paragraphs }), { word: "actionEngineInvalidReply" });
});

test("Find Citations keeps paragraph positions in a long book", async (t) => {
  // This stand-in uses 1 MiB stdio frames. The pane's larger RPC is tested in word/tests.rs.
  const filler = "The shore moves a little every winter. ".repeat(36);
  const body = [...Array(700).fill(filler), "Harbours grow (Fen, 2021).", filler];
  const { find } = await typedDocument(t, body);
  const { typed } = await find();
  assert.deepEqual(typed.map(({ text, paragraph, sure }) => [text, paragraph, sure]), [["(Fen, 2021)", 700, true]]);
});

test("a repaired citation has the words its row showed, or nothing is written", async (t) => {
  const body = ["Glass (Moss, 2020a) and lamps (Moss, 2020b)."];
  const { doc, ask, find, paragraphs } = await typedDocument(t, body);
  const { scan, typed: [first, second] } = await find();
  assert.deepEqual([first, second].map(({ references }) => references[0].candidates[0].title), ["Invented lanterns", "Invented mirrors"]);
  // One alone needs no letter, so the person sees that first.
  const one = { ...chosen(second), says: second.cite };
  const { other } = await repairTyped(doc, scan, [one], ask, "apa");
  assert.deepEqual([...other], [[second.index, "(Moss, 2020)"]]);
  assert.deepEqual(paragraphs(), body);
  // The wrong work for each would swap the letters, so nothing is written.
  const both = [first, second].map((citation) => ({ ...chosen(citation), says: citation.cite }));
  const wrong = both.map(({ index, says }, i) => ({ ...both[1 - i], index, says }));
  const swapped = await repairTyped(doc, scan, wrong, ask, "apa");
  assert.deepEqual([...swapped.other.values()], ["(Moss, 2020b)", "(Moss, 2020a)"]);
  assert.deepEqual(paragraphs(), body);
  assert.deepEqual(await repairTyped(doc, scan, both, ask, "apa"), { repaired: 2 });
  assert.deepEqual(paragraphs(), body);
});

test("Find Citations reads each cited paragraph once and protects only local formatting", async () => {
  const word = new Word();
  const doc = document(word.context);
  const cite = "(Fen, 2021)";
  word.paragraph("An introduction.");
  word.paragraph(`See ${cite} and ${cite}.`);
  word.paragraph(`See ${cite}.`);
  const run = (text, look = "") => `<w:r><w:rPr><w:lang w:val="en-US"/>${look}</w:rPr><w:t>${text}</w:t></w:r>`;
  word.main[1].look = run("See ") + run(cite, '<w:rStyle w:val="Strong"/>') + run(` and ${cite}.`);
  word.main[2].look = run("See ") + run(cite) + run(".");
  const lookup = () => [{ paragraph: 1, nth: 0 }, { paragraph: 1, nth: 1 }, { paragraph: 2, nth: 0 }]
    .map((entry) => ({ ...entry, cite }));
  const scan = await doc.typed(lookup);
  assert.deepEqual(scan.places, ["formatted", "text", "text"]);
  assert.deepEqual(word.main.map(({ reads }) => reads ?? 0), [0, 1, 1]);
  await assert.rejects(doc.links(scan, [{ index: 2, says: cite, records: [{ title: "Title" }] }], false, ({ fields }) => {
    word.main[2].look = run("See ") + run(cite, "<w:b/>") + run(".");
    return { edits: [{ id: "clue-2", text: cite, expect: fields[0].code,
      code: ' ADDIN ZOTERO_ITEM CSL_CITATION {"citationItems":[{"itemData":{"title":"Title"}}]} ', paragraphs: [[{ text: cite }]] }] };
  }, "apa"), { word: "actionTypedChanged" });
});

test("the two Okafor years get distinct suggestions and the stronger reason", async () => {
  const candidate = key => ({item: {library: "paper", key}, authors: [], record: {}});
  const [weather, tides, lamps] = ["weather", "tides", "lamps"].map(candidate);
  const references = [
    { text: "Fen", doubt: "no-list", candidates: [weather] },
    { text: "Okafor", doubt: "several", candidates: [tides, lamps] },
    { text: "Okafor", doubt: "several", candidates: [tides, lamps] },
  ];
  const citation = { paragraph: 0, nth: 0, text: "Okafor", cite: "Okafor", references, distinct: [0, 1, 0] };
  const [first, second] = await document(new Word().context).review({rows:[citation, {...citation, distinct: [0, 1, null]}]});
  assert.deepEqual(first.picks, [0, 1, 0]);
  assert.deepEqual(first.doubts, ["several"]);
  assert.deepEqual(chosen(citation, first.picks).references.map(({ item }) => item.value.key), ["weather", "lamps", "tides"]);
  assert.deepEqual(second.picks, [0, 1, null]);
});

// The field response for a repair, with the whole reviewed record.
async function repairRows(t, count) {
  const body = Array(count).fill("(Fen, 2021)");
  const { word, doc, ask, find } = await typedDocument(t, body,
    "@book{fen2021, author = {Fen, Tavi}, title = {Invented harbours}, publisher = {Harbour Press}, year = {2021}}", []);
  const { scan } = await find();
  const rows = scan.citations.map(({ references, ...row }) => ({
    ...row, references: references.map(({ candidates, text }) => ({ candidates, text })),
  }));
  const selected = rows.map((row, index) => ({ ...chosen({ ...row, index }), says: row.cite }));
  return { word, doc, scan, selected, ask, rows };
}

test("a changed publisher excludes only its own citation and the rest are formatted again", async (t) => {
  const { doc, scan, selected, ask, word } = await repairRows(t, 2);
  let previews = 0;
  const result = await repairTyped(doc, scan, selected, async (params) => {
    const answer = await ask(params);
    if (answer.edits.length && ++previews === 2) {
      answer.edits[0].code = answer.edits[0].code.replace("Harbour Press", "Other Press");
    }
    return answer;
  }, "apa");
  assert.deepEqual(result, { repaired: 1, left: [{ index: 0, changed: true }] });
  assert.equal(word.main[0].text, "(Fen, 2021)");
  assert.ok(word.main[1].code);
});

test("comments, bookmarks and revisions added to part of a match after preview survive Repair", async (t) => {
  const { word, doc, scan, selected, ask } = await repairRows(t, 4);
  word.main[0].comments = [{ text: "Check the name" }];
  word.main[1].bookmarks = ["name"];
  word.main[2].look = "<w:r><w:t>(</w:t></w:r><w:ins><w:r><w:t>Fen</w:t></w:r></w:ins><w:r><w:t>, 2021)</w:t></w:r>";
  const result = await repairTyped(doc, scan, selected, ask, "apa");
  assert.deepEqual(result.left.map(({ index }) => index), [0, 1, 2]);
  assert.deepEqual(word.main.map((part) => Boolean(part.code)), [false, false, false, true]);
});

test("locked content is never ticked and a write failure can mean a partial repair", async (t) => {
  const { word, doc, rows, ask } = await repairRows(t, 3);
  word.controls = [{ cannotEdit: true, getRange: () => ({
    compareLocationWith: (range) => ({ value: range.owner === word.main[0] ? "Contains" : "Before" }),
  }) }];
  const { scan, typed } = await findTyped(doc, async () => ({ citations: rows }), ask, "apa");
  assert.deepEqual(typed.map(({ sure }) => sure), [false, true, true]);
  const selected = typed.slice(1).map((row) => ({ ...chosen(row), says: row.cite }));
  let stopped = false;
  word.context.sync = async () => {
    if (!stopped && word.main.some(({ code }) => code)) {
      stopped = true;
      throw new Error("Word stopped");
    }
  };
  assert.deepEqual(await repairTyped(doc, scan, selected, ask, "apa"), { partial: true });
  assert.equal(word.main[0].text, "(Fen, 2021)");
});

test("Repair never trades visible words for an empty or code-only field", async (t) => {
  for (const invalid of [{ paragraphs: [[{ text: " " }]] }, { code_only: true }]) {
    const { word, doc, scan, selected, ask } = await repairRows(t, 1);
    let previewed = false;
    await assert.rejects(repairTyped(doc, scan, selected, async (params) => {
      const answer = await ask(params);
      if (answer.edits.length) {
        if (previewed) Object.assign(answer.edits[0], invalid);
        previewed = true;
      }
      return answer;
    }, "apa"), { word: "actionCluesNotFormatted" });
    assert.equal(word.main[0].text, "(Fen, 2021)");
  }
});

test("Repair names Track Changes if Word cannot restore it after writing", async (t) => {
  const { word, doc, scan, selected, ask } = await repairRows(t, 1);
  let mode = "TrackMineOnly";
  Object.defineProperty(word.context.document, "changeTrackingMode", {
    get: () => mode, set: (wanted) => { if (wanted === "Off") mode = wanted; },
  });
  await assert.rejects(repairTyped(doc, scan, selected, ask, "apa"), { word: "actionTracking" });
  assert.ok(word.main[0].code);
});

test("Repair checks the whole paragraph again in the final Word batch", async (t) => {
  const { word, doc, scan, selected, ask } = await repairRows(t, 1);
  // Editing unrelated prose leaves both the search hit and its Open XML intact.
  const prose = word.paragraph("Original prose");
  const current = await doc.typed(() => scan.citations);
  word.context.sync = async () => {
    if (word.main[0].reads === 3) prose.text = "Edited prose";
  };
  await assert.rejects(repairTyped(doc, current, selected, ask, "apa"), { word: "actionTypedChanged" });
  assert.equal(word.main[0].text, "(Fen, 2021)");
  assert.equal(word.main[1].text, "Edited prose");
});

test("Repair cannot write into a protected or inactive document", async (t) => {
  for (const active of [false, true]) {
    const { word, doc, scan, selected, ask } = await repairRows(t, 1);
    word.context.document.activeWindow.isActive = active;
    word.context.document.isReadOnly = active;
    await assert.rejects(repairTyped(doc, scan, selected, ask, "apa"), {
      word: active ? "actionProtected" : "actionDocumentChanged",
    });
    assert.equal(word.main[0].text, "(Fen, 2021)");
  }
});

test("the whole italic title of an anonymous book must come back in italics", async (t) => {
  const title = "Songs of the Night Ferry";
  const cite = `(${title}, 2019)`;
  const { word, doc, ask, find } = await typedDocument(t, [cite, cite],
    "@book{songs, title={Songs of the night ferry}, year={2019}, publisher={Imaginary Press}}",
    ["References", "Songs of the night ferry. (2019). Imaginary Press."]);
  const run = (text, props = "") => `<w:r><w:rPr>${props}</w:rPr><w:t>${text}</w:t></w:r>`;
  word.main[0].look = run("(") + run(title, "<w:i/>") + run(", 2019)");
  word.main[1].look = run("(") + run(title, "<w:i/><w:b/>") + run(", 2019)");
  const { scan, typed } = await find();
  assert.deepEqual(typed.map(({ place, sure }) => [place, sure]), [["text", true], ["formatted", false]]);
  const selected = [{ ...chosen(typed[0]), says: cite }];
  const plain = async (params) => {
    const answer = structuredClone(await ask(params));
    for (const edit of answer.edits ?? []) {
      for (const part of edit.paragraphs.flat()) part.italic = false;
    }
    return answer;
  };
  await assert.rejects(repairTyped(doc, scan, selected, plain, "apa"), { word: "actionTypedChanged" });
  assert.deepEqual(await citations(doc), []);
  assert.deepEqual(await repairTyped(doc, scan, selected, ask, "apa"), { repaired: 1 });
});

test("Find Citations leaves a citation with a formatted surname as text, even if styled after preview", async (t) => {
  const body = ["(Fen, 2021)", "(Fen, 2021)", "(Fen, 2021)", "(Fen, 2021)"];
  const { word, doc, ask, find, paragraphs } = await typedDocument(t, body);
  const styled = (properties) => `<w:r><w:t>(</w:t></w:r><w:r><w:rPr>${properties}</w:rPr><w:t>Fen</w:t></w:r>
    <w:r><w:t>, 2021)</w:t></w:r>`;
  word.main[0].look = styled("<w:i/>");
  word.main[1].look = styled("<w:b/>");
  word.main[2].look = styled('<w:highlight w:val="yellow"/>');
  const { scan, typed } = await find();
  assert.deepEqual(typed.map(({ place, sure }) => [place, sure]), [
    ["formatted", false], ["formatted", false], ["formatted", false], ["text", true],
  ]);
  word.main[3].look = styled("<w:b/>");
  await assert.rejects(repairTyped(doc, scan, [{ ...chosen(typed[3]), says: typed[3].cite }], ask, "apa"),
    { word: "actionTypedChanged" });
  assert.deepEqual(paragraphs(), body);
  assert.deepEqual(await citations(doc), []);
});

test("Repair checks the final words again if the library changes after preview", async (t) => {
  const body = ["Harbours grow (Fen, 2021)."];
  const { doc, ask, find, paragraphs } = await typedDocument(t, body);
  const { scan, typed: [fen] } = await find();
  let formatted = 0;
  const changed = async (params) => {
    const answer = await ask(params);
    const edit = answer.edits.find(({ id }) => id === "clue-0");
    if (edit && ++formatted === 2) edit.paragraphs = [[{ text: "(Bay, 2021)" }]];
    return answer;
  };
  const result = await repairTyped(doc, scan, [{ ...chosen(fen), says: fen.cite }], changed, "apa");
  assert.deepEqual(result, { other: new Map([[0, "(Bay, 2021)"]]) });
  assert.deepEqual(paragraphs(), body);
  assert.deepEqual(await citations(doc), []);
});

test("Find Citations leaves a style with notes and a changed document alone", async (t) => {
  const body = ["Harbours grow (Fen, 2021)."];
  const { word, doc, ask, find } = await typedDocument(t, body);
  const { scan, typed } = await find();
  const selected = typed.map((citation) => ({ ...chosen(citation), says: citation.cite }));
  await assert.rejects(repairTyped(doc, scan, selected, ask, "chicago-notes-bibliography"), { word: "actionTypedNotes" });
  word.main[0].text = "Harbours may grow (Fen, 2021).";
  await assert.rejects(repairTyped(doc, scan, selected, ask, "apa"), { word: "actionTypedChanged" });
  assert.equal(word.texts()[0], "Harbours may grow (Fen, 2021).");
  // Word finds it less often than the text has it, as in deleted text under Track Changes.
  const paragraph = word.main[0];
  Object.defineProperty(paragraph, "text", { get: () => "Harbours grow (Fen, 2021)." });
  const { body: main } = word.context.document;
  const { items } = main.paragraphs;
  items[0].search = () => ({ load() {}, items: [] });
  Object.defineProperty(main, "paragraphs", { value: { load() {}, items } });
  assert.deepEqual((await find()).typed.map(({ place, sure }) => [place, sure]), [["lost", false]]);
});

test("narrative offers are unchecked and the checked rows repair together", async (t) => {
  const body = ["Relevo: Vale (2024)", "Figura 1. Vale (2024)", "Hollow’s (1998)"];
  const { doc, ask, find, paragraphs } = await typedDocument(t, body,
    "@article{m, author={Vale, Mira}, year={2024}, title={Lantern gardens and the rhythm of imaginary cities}, journal={Journal of Invented Landscapes}}\n" +
    "@book{b, author={Hollow, Bram}, year={1998}, title={Pilots and their promises}, publisher={Paper Sky Press}}",
    ["Vale, M. (2024). Lantern gardens and the rhythm of imaginary cities. Journal of Invented Landscapes.",
      "Hollow, B. (1998). Pilots and their promises. Paper Sky Press."]);
  const { scan, typed } = await find();
  assert.deepEqual(typed.map(({ sure, place, references }) =>
    [sure, place, references[0].suppress_author, references[0].candidates[0].key]),
  [[false, "text", true, "m"], [false, "text", true, "m"], [false, "text", true, "b"]]);
  const selected = typed.map((row) => ({ ...chosen(row), says: row.cite }));
  assert.deepEqual(await repairTyped(doc, scan, selected, ask, "apa"), { repaired: 3 });
  assert.deepEqual(paragraphs(), body);
});

test("equal citations keep their occurrence even beside formatting and stop when another appears", async (t) => {
  const cite = "(Fen, 2021)";
  const text = `${cite} and ${cite}.`;
  for (const take of [0, 1]) {
    const { word, doc, ask, find } = await typedDocument(t, [text]);
    if (take) word.main[0].look = `<w:r><w:rPr><w:b/></w:rPr><w:t>${cite}</w:t></w:r><w:r><w:t> and ${cite}.</w:t></w:r>`;
    const { scan, typed } = await find();
    const selected = [{ ...chosen(typed[take]), says: cite }];
    word.main[0].text += cite;
    await assert.rejects(repairTyped(doc, scan, selected, ask, "apa"), { word: "actionTypedChanged" });
    word.main[0].text = text;
    await repairTyped(doc, scan, selected, ask, "apa");
    assert.equal(word.main.findIndex((part) => part.code) > 0 && word.main[0].text.includes(cite), Boolean(take));
  }
});

const authors = ["Alder", "Bell", "Cove", "Drake", "Elm", "Finch", "Gale", "Hart", "Ives", "Jade",
  "Kite", "Larch", "Marchant", "North", "Oakes", "Pike", "Quill", "Rowan", "Stone", "Tern", "Underwood",
  "Vale", "West", "Yarrow", "Zinn"];
const topics = ["Tides", "Lanterns", "Pilots", "Charts", "Birds"];
const shores = ["Grey Sound", "Bell Island", "Coral Reach", "West Bay", "North Pier"];
const paper = authors.map((family, i) => {
  const title = `${topics[i % 5]} at ${shores[Math.floor(i / 5)]}`;
  const common = `ref${i}, author={${family}, Ada${i % 3 ? "" : " and Rivers, Cal"}}, title={${title}}, year={${2000 + i}}`;
  if (i % 5 === 4) return `@book{${common}, publisher={Harbour Press}, address={Port Blue}, edition={2}}`;
  return `@article{${common}, journal={Journal of Imaginary Coasts}, volume={${i + 2}}, number={${1 + i % 3}},
    pages={${11 + i}--${19 + i}}, doi={10.5555/coast.${i}}}`;
}).join("\n");

async function rendered(engine, style) {
  const fields = authors.map((_, i) => ({
    id: `b${i + 1}`, note: 0, text: "", code: PLACEHOLDER,
    set: { citation: [{ item: { by: "key", value: `ref${i}` } }] },
  }));
  fields.push({ id: "list", note: 0, text: "", code: BIBLIOGRAPHY });
  const result = await engine.call("fields", { app: "word", style, fields });
  assert.equal(result.outcome, "refreshed", JSON.stringify(result.detail));
  const edits = new Map(result.edits.map((edit) => [edit.id, editText(edit)]));
  return { body: fields.slice(0, -1).map(({ id }) => edits.get(id)), entries: edits.get("list").split("\r") };
}

test("bracketed author-year citations against three lists rendered as Word text", async (t) => {
  const { engine, ask } = await typedDocument(t, [], paper, []);
  const apa = await rendered(engine, "apa");
  for (const style of ["apa", "vancouver", "chicago-author-date"]) {
    const { body, entries } = style === "apa" ? apa : await rendered(engine, style);
    const word = new Word();
    // Numeric callouts have no names. Keep the same APA callouts for the numbered list.
    const calls = style === "vancouver" ? apa.body : body;
    for (const text of [...calls, "References", ...entries]) word.paragraph(text);
    const { typed } = await findTyped(document(word.context), (p) => engine.call("typed-citations", p),
      ask, style === "vancouver" ? "apa" : style);
    const ticks = typed.filter(({ sure }) => sure);
    for (const row of ticks) assert.equal(row.references[0].candidates[0].key, `ref${row.paragraph}`);
    t.diagnostic(`${style} ${ticks.length}/${calls.length}`);
    assert.ok(ticks.length >= calls.length * 0.8, JSON.stringify(typed.filter(({ sure }) => !sure).map(({ text }) => text)));
  }
});

test("Lee's unchanged words cannot confirm a different embedded work", async (t) => {
  const body = ["(Lee, 2026)"];
  const { doc, ask, find, paragraphs } = await typedDocument(t, body,
    "@book{atlas2026, author={Lee, Ada}, year={2026}, title={An Invented Atlas}, publisher={Invented Press}, doi={10.5555/invented-atlas}}",
    ["Lee, A. (2026). An Invented Atlas. Invented Press."]);
  const { scan, typed: [lee] } = await find();
  assert.ok(lee.sure);
  const selected = [{ ...chosen(lee), says: lee.cite }];
  for (const [from, to] of [["An Invented Atlas", "A Different Book"], ["10.5555/invented-atlas", "10.5555/different-book"],
    ["Ada", "Anne"], ["2026", "2025"], ["", "(Lee, 2025)"]]) {
    let previews = 0;
    const result = await repairTyped(doc, scan, selected, async (params) => {
      const answer = await ask(params);
      const edit = answer.edits.find(({ id }) => id === "clue-0");
      if (edit && ++previews === 2) {
        if (from) {
          assert.ok(edit.code.includes(from));
          edit.code = edit.code.replaceAll(from, to);
        } else edit.paragraphs = [[{ text: to }]];
      }
      return answer;
    }, "apa").catch((error) => error);
    if (from) assert.deepEqual(result, { repaired: 0, left: [{ index: 0, changed: true }] }, from);
    else assert.equal(result.other.get(0), "(Lee, 2025)");
    assert.deepEqual(paragraphs(), body);
    assert.deepEqual(await citations(doc), []);
  }
});

test("quoted, revised and directly formatted Hollow citations stay unticked", async (t) => {
  const cite = "(Hollow, 1998)";
  const body = ['She wrote: "We left (Hollow, 1998, pp. 4-6)."', "We agree (Hollow, 1998).", cite, cite, cite, cite, cite];
  const { word, find } = await typedDocument(t, body,
    "@book{h, author={Hollow, Bram}, year={1998}, title={Pilots and their promises}, publisher={Paper Sky Press}}",
    ["Hollow, B. (1998). Pilots and their promises. Paper Sky Press."]);
  const run = (text, props = "") => `<w:r><w:rPr>${props}</w:rPr><w:t>${text}</w:t></w:r>`;
  word.main[1].look = run("We agree (H") + `<w:ins>${run("oll")}</w:ins>` + run("ow, 1998).");
  word.main[2].look = run(cite, "<w:b/>");
  word.main[3].look = run(cite, "<w:i/>");
  word.main[4].look = "<w:del><w:r><w:delText>(Hollow, 1998)</w:delText></w:r></w:del>";
  word.main[5].look = run("(H") + "<w:del><w:r><w:delText>a</w:delText></w:r></w:del>" + run("ollow, 1998)");
  word.main[6].look = "<w:pPr><w:rPr><w:b/></w:rPr></w:pPr>" + run(cite);
  const { typed } = await find();
  assert.deepEqual(typed.map(({ sure }) => sure), body.map(() => false));
});

test("Repair leaves handwritten words in a live bibliography without a digest", async (t) => {
  const { word, doc, ask, find } = await typedDocument(t, ["Read (Fen, 2021)."]);
  const list = new Field(word.main);
  list.code = BIBLIOGRAPHY;
  const text = "An entry with my handwritten note.";
  list.result.insertText(text, "Replace");
  word.main.push(list);
  const { scan, typed: [row], count } = await find();
  assert.equal(row.sure, true);
  assert.deepEqual(await repairTyped(doc, scan, [{ ...chosen(row), says: row.cite }], ask, "apa", count), { repaired: 1 });
  assert.equal(list.result.text, text);
  assert.equal(list.code, BIBLIOGRAPHY);
  assert.equal(count, 0);
});

test("Repair leaves bold in an unchanged live citation", async (t) => {
  const { word, doc, ask, find } = await typedDocument(t, ["(Fen, 2021)", "(Fen, 2021)"]);
  const repair = async () => {
    const { scan, typed: [row] } = await find();
    const selected = [{ ...chosen(row), says: row.cite }];
    const { count } = await typedWords(doc, scan, selected, ask, "apa");
    assert.deepEqual(await repairTyped(doc, scan, selected, ask, "apa", count), { repaired: 1 });
  };
  await repair();
  const [live] = citedFields(word);
  live.result.font.set({ bold: true });
  await repair();
  assert.equal(live.result.runs[0].font.bold, true);
  assert.equal(citedFields(word).length, 2);
});

test("the Vale preview counts the other citation and the live list before Repair", async (t) => {
  const { word, doc, ask, edit, find } = await typedDocument(t, ["Read (Vale, 2024).",
    "Vale, M. (2024). Lantern gardens and the rhythm of imaginary cities. Journal of Invented Landscapes.",
    "Vale (2026) found it.", "Vale, A. (2026). An Invented Lantern. Fictional Press."],
    "@article{m, author={Vale, Mira}, year={2024}, title={Lantern gardens and the rhythm of imaginary cities}, journal={Journal of Invented Landscapes}}\n" +
    "@book{a, author={Vale, Ada}, year={2026}, title={An Invented Lantern}, publisher={Fictional Press}}", []);
  const first = await find();
  const one = (row) => [{ ...chosen(row), says: row.cite }];
  await repairTyped(doc, first.scan, one(first.typed[0]), ask, "apa");
  word.caret = word.main.length;
  await run("bibliography", { style: "apa" }, doc, edit);
  const { scan, typed: [row] } = await find();
  assert.equal(row.sure, false);
  assert.equal(row.references[0].candidates[0].title, "An Invented Lantern");
  const selected = one(row);
  const preview = await typedWords(doc, scan, selected, ask, "apa");
  assert.equal(preview.count, 2);
  const before = await doc.read();
  let calls = 0;
  const changed = await repairTyped(doc, scan, selected, async (params) => {
    const result = await ask(params);
    if (result.edits.some(({ id }) => id.startsWith("clue-")) && ++calls === 2)
      result.edits = result.edits.filter(({ code }) => !code.includes("ZOTERO_BIBL"));
    return result;
  }, "apa", preview.count);
  assert.equal(changed.count, 1);
  assert.deepEqual(await doc.read(), before);
  const [live] = citedFields(word);
  const plain = live.result.runs;
  live.result.runs = [
    { text: "(", font: {} }, { text: "Vale", font: { bold: true } }, { text: ", 2024)", font: {} },
  ];
  await assert.rejects(repairTyped(doc, scan, selected, ask, "apa", preview.count), { word: "actionTypedChanged" });
  assert.deepEqual(await doc.read(), before);
  assert.equal(live.result.runs[1].font.bold, true);
  live.result.runs = plain;
  const list = citedFields(word).find(({ code }) => code.includes("ZOTERO_BIBL"));
  for (const field of [live, list]) {
    for (const anchor of ["bookmark", "comment"]) {
      field[anchor] = true;
      const annotated = await doc.read();
      await assert.rejects(repairTyped(doc, scan, selected, ask, "apa", preview.count), { word: "actionTypedChanged" });
      assert.equal(field[anchor], true);
      assert.deepEqual(await doc.read(), annotated);
      delete field[anchor];
      assert.deepEqual(await doc.read(), before);
    }
  }
  const original = list.result.runs;
  list.result.runs = original.map((run) => ({ ...run, font: { ...run.font, bold: true } }));
  await assert.rejects(repairTyped(doc, scan, selected, ask, "apa", preview.count), { word: "actionTypedChanged" });
  assert.deepEqual(await doc.read(), before);
  assert.equal(list.result.runs[0].font.bold, true);
  list.result.runs = original;
  assert.deepEqual(await repairTyped(doc, scan, selected, ask, "apa", preview.count), { repaired: 1 });
  assert.equal((await citations(doc))[0].text, "(M. Vale, 2024)");
});

const apa = (word, command, values) => run(command, { style: "apa", ...values }, document(word.context), edit);

test("the pane's selected style starts a new document and preserves its Zotero style", async () => {
  const word = new Word();
  const doc = document(word.context);
  await run("insert", { style: "chicago-notes-bibliography", defaultStyle: true, key: "fen2023" }, doc, edit);
  await run("insert", { style: "apa", defaultStyle: true, key: "vale2024" }, doc, edit);
  assert.match(word.texts()[0], /^\[1\] Rowan Fen/);
  assert.match(word.texts()[1], /^\[2\] Avery Vale/);
});

test("citations, a locator edit and a bibliography in Zotero's fields", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024", page: "7" });
  await apa(word, "insert", { key: "fen2023" });
  await apa(word, "bibliography", {});
  // A citation right after another gets a space of its own.
  assert.deepEqual(word.texts().slice(0, 3), ["(Vale, 2024, p. 7)", " ", "(Fen, 2023)"]);
  const [, , , bibliography] = word.main;
  assert.match(bibliography.code, /^ ADDIN ZOTERO_BIBL /);
  // After a blank line, under a heading at the document's top section level.
  assert.deepEqual(word.titles.map(({ text, styleBuiltIn }) => [text, styleBuiltIn]), [["", "Normal"], ["References", "Heading1"]]);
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
  assert.deepEqual(await run("refresh", {}, document(word.context), edit), { written: 0, kept: [] });
});

test("the heading Ibis wrote follows its list, and the person's own stays", async () => {
  const headings = ({ titles }) => titles.map(({ text }) => text).filter(Boolean);
  const listed = async () => {
    const word = new Word();
    await apa(word, "insert", { key: "vale2024" });
    await apa(word, "bibliography", {});
    return word;
  };
  const mla = (word) => run("refresh", { style: "modern-language-association" }, document(word.context), edit);
  const word = await listed();
  await mla(word);
  assert.deepEqual(headings(word), ["Works Cited"]);
  await run("undo", {}, document(word.context), edit);
  assert.deepEqual(headings(word), ["References"]);
  await run("undo", {}, document(word.context), edit);
  assert.deepEqual(headings(word), []);
  const own = await listed();
  own.titles.at(-1).text = "Sources";
  await mla(own);
  assert.deepEqual(headings(own), ["Sources"]);
  const linked = await listed();
  linked.titles.at(-1).bookmark = "_Toc1";
  await mla(linked);
  assert.deepEqual(headings(linked), ["References"]);
});

test("a bibliography under a last section's heading gets its own, and one under its own heading does not", async () => {
  const conclusion = new Word();
  conclusion.before = { text: "Conclusion", styleBuiltIn: "Heading1" };
  await apa(conclusion, "insert", { key: "vale2024" });
  await apa(conclusion, "bibliography", {});
  assert.ok(conclusion.titles.some(({ text, styleBuiltIn }) => text === "References" && styleBuiltIn === "Heading1"));
  const titled = new Word();
  titled.before = { text: "References", styleBuiltIn: "Heading1" };
  await apa(titled, "insert", { key: "vale2024" });
  await apa(titled, "bibliography", {});
  assert.deepEqual(titled.titles ?? [], []);
});

test("an in-text citation typed against a word gets a space, and none after a space or bracket", async () => {
  const word = new Word();
  word.type("Marsh maps were redrawn");
  await apa(word, "insert", { key: "vale2024" });
  word.type(" twice, ");
  await apa(word, "insert", { key: "fen2023" });
  word.type(" (");
  await apa(word, "insert", { key: "vale2024" });
  assert.deepEqual(word.texts().map((text) => text.replace(/\(.*\)/, "C")), [
    "Marsh maps were redrawn", " ", "C", " twice, ", "C", " (", "C",
  ]);
});

test("a quotation found in a PDF goes in at the cursor, then its citation after a space", async () => {
  const word = new Word();
  word.type("As the survey says,");
  await document(word.context).type("“The harbour was charted.”");
  await apa(word, "insert", { key: "vale2024", page: "1" });
  assert.deepEqual(word.texts(), ["As the survey says,", " “The harbour was charted.”", " ", "(Vale, 2024, p. 1)"]);
});

test("a quotation goes again when Ibis refuses its citation", async () => {
  const word = new Word();
  word.type("As the survey says,");
  const doc = document(word.context);
  const typed = await doc.type("“The harbour was charted.”");
  await assert.rejects(run("insert", { style: "apa", key: "absent" }, doc, edit), /refused/);
  await typed.remove();
  assert.equal(word.texts().join(""), "As the survey says,");
});

test("removing a refused quotation never deletes a subsequent edit to its range", async () => {
  const word = new Word();
  const typed = await document(word.context).type("“The harbour was charted.”");
  word.main[0].text += " My own words.";
  await assert.rejects(typed.remove(), { word: "actionDocumentChanged" });
  assert.equal(word.texts().join(""), "“The harbour was charted.” My own words.");
});

test("a citation is shown in the text: its field, or its note's reference mark", async () => {
  const word = new Word();
  const doc = document(word.context);
  word.type("Marsh maps ");
  await apa(word, "insert", { key: "vale2024" });
  word.type(" and ");
  await apa(word, "insert", { key: "fen2023" });
  assert.equal(await doc.reveal("b2"), true);
  assert.equal(word.selected, word.main.at(-1));
  await run("refresh", { style: "chicago-notes-bibliography" }, doc, edit);
  assert.equal(await doc.reveal("n1.1"), true);
  assert.ok(word.selected.notes);
  assert.equal(await doc.reveal("b9"), false);
});

test("the Document tab groups citations under the heading before each, in the text or a note", async () => {
  const word = new Word();
  const doc = document(word.context);
  await apa(word, "insert", { key: "vale2024" });
  word.heading("Methods", 2);
  word.type("Marsh maps ");
  await apa(word, "insert", { key: "fen2023" });
  await apa(word, "insert", { key: "vale2024" });
  assert.deepEqual((await survey(doc)).sections, { headings: [{ text: "Methods", level: 2 }], under: { b1: -1, b2: 0, b3: 0 } });
  await run("refresh", { style: "chicago-notes-bibliography" }, doc, edit);
  assert.deepEqual((await survey(doc)).sections.under, { "n1.1": -1, "n2.1": 0, "n3.1": 0 });
  assert.deepEqual((await survey(document(new Word().context))).sections, { headings: [], under: {} });
});

test("footnotes and endnotes interleave at their references", async () => {
  const word = new Word();
  const notes = Array.from({ length: 4 }, (_, i) => word.noteAt(i));
  const { body } = word.context.document;
  body.footnotes = { load() {}, items: [notes[1], notes[3]] };
  body.endnotes = { load() {}, items: [notes[0], notes[2]] };
  for (const { notes: story } of notes) {
    story.push(Object.assign(new Field(story), { code: " ADDIN ZOTERO_ITEM CSL_CITATION {}" }));
  }
  const { fields } = await document(word.context).read();
  assert.deepEqual(fields.map(({ id }) => id), ["e1.1", "n1.1", "e2.1", "n2.1"]);
});

test("the Document tab finds the bibliography", async () => {
  const word = new Word();
  const doc = document(word.context);
  assert.equal((await survey(doc)).bibliography, null);
  await apa(word, "insert", { key: "vale2024" });
  await apa(word, "bibliography", {});
  const shown = await survey(doc);
  assert.equal(shown.citations.length, 1);
  assert.equal(typeof shown.bibliography, "string");
  assert.equal(await doc.reveal(shown.bibliography), true);
});

test("a document Writer saved with its citations as text is not taken for one without citations", async () => {
  const word = new Word();
  const doc = document(word.context);
  assert.equal(await citationsLost(await survey(doc), ibis), false);
  await apa(word, "insert", { key: "vale2024" });
  const surveyed = await survey(doc);
  assert.equal(await citationsLost(surveyed, ibis), false);
  assert.equal(await citationsLost({ ...surveyed, empty: true }, ibis), false);
  const prefs = surveyed.prefs.replace('value="Field"', 'value="ReferenceMark"');
  assert.equal(await citationsLost({ ...surveyed, empty: true, prefs }, ibis), true);
});

test("a cited work is one work by its identity, however its citations spell it", () => {
  const item = (title, { csl, ...extra } = {}) => ({ csl: { title, issued: { "date-parts": [[2024]] }, ...csl }, ...extra });
  const same = "id:" + "a".repeat(64);
  assert.equal(workKey(item("Lanterns", { reference: same })), workKey(item("Lanterns of the North", { reference: same })));
  assert.equal(workKey(item("Lanterns", { csl: { DOI: "https://doi.org/10.1/ABC" } })), workKey(item("lanterns!", { csl: { DOI: "10.1/abc" } })));
  assert.notEqual(workKey(item("Lanterns", { csl: { DOI: "10.1/a" } })), workKey(item("Lanterns", { csl: { DOI: "10.1/b" } })));
  assert.equal(workKey(item("Lanterns", { uri: "http://zotero.org/users/1/items/AB" })), "http://zotero.org/users/1/items/AB");
  assert.equal(workKey(item("Lanterns")), workKey(item(" lanterns ")));
  const records = citedRecords([
    { items: [item("Lanterns", { reference: same }), item("Lanterns, revised title", { reference: same })] },
    { items: [item("Notes", { csl: { DOI: "10.1/a" } }), item("Notes", { csl: { DOI: "10.1/b" } })] },
  ]);
  assert.equal(records.length, 3);
  // Two introductions of one year, and two chapters that carry their book's DOI.
  const by = (family, title, csl) => item(title, { csl: { author: [{ family }], ...csl } });
  assert.deepEqual(citedRecords([{ items: [
    by("Vale", "Introduction"), by("Moreno", "Introduction"), by("Vale", "introduction "),
    by("Vale", "Lamps", { DOI: "10.5555/book" }), by("Vale", "Wicks", { DOI: "10.5555/book" }),
  ] }]).map(({ title, author }) => `${author[0].family} ${title}`),
  ["Vale Introduction", "Moreno Introduction", "Vale Lamps", "Vale Wicks"]);
});

test("the works a document cites export once each, with a key for every one", async () => {
  const work = (title, family, year, extra = {}) => ({ csl: { title, author: [{ family }], issued: { "date-parts": [[year]] }, ...extra } });
  const records = citedRecords([
    { items: [work("Lanterns", "Øster", 2024, { type: "book" }), work("Maps", "Øster", 2024, { type: "book" })] },
    { items: [work("Lanterns", "Øster", 2024, { type: "book" }), work("Harbours", "Vale", 2019, { "citation-key": "vale-harbours" }), { csl: undefined }] },
  ]);
  assert.deepEqual(records.map(({ id, type }) => [id, type]), [["oster2024", "book"], ["oster2024a", "book"], ["vale-harbours", "document"]]);
  const { stdout } = await promisify(execFile)(executable, [
    "call", "records", "--params", JSON.stringify({ records, output: { kind: "preset", name: "bibtex" } }), "--json",
  ]);
  const text = JSON.parse(stdout).data.text;
  assert.match(text, /@book\{oster2024,/);
  assert.match(text, /@book\{oster2024a,/);
  assert.match(text, /\{vale-harbours,/);
});

test("the Word pane writes a refreshable field and preferences in one changing sync", async () => {
  for (const style of ["apa", "chicago-notes-bibliography"]) {
    const word = new Word();
    word.type("Evidence");
    const doc = document(word.context);
    const state = () => JSON.stringify([word.texts(), word.properties]);
    let last = state();
    let changes = 0;
    word.context.sync = async () => {
      if (last !== state()) changes++;
      last = state();
    };
    await run("insert", { style, key: "vale2024", page: "7" }, doc, edit);
    assert.equal(changes, 1);
    assert.equal(word.caret, word.main.length);
    const { prefs, fields } = await doc.read();
    assert.match(prefs, /<style/);
    assert.match(fields[0].code, /ADDIN ZOTERO_ITEM CSL_CITATION /);
    assert.match(fields[0].text, /7/);
    assert.equal(fields[0].note, style === "apa" ? 0 : 1);
    assert.equal((await run("refresh", {}, doc, edit)).written, 0);
  }
});

test("a pane insertion renumbers existing fields and keeps the document style", async () => {
  const word = new Word();
  const doc = document(word.context);
  await run("insert", { style: "ieee", key: "fen2023" }, doc, edit);
  await run("bibliography", {}, doc, edit);
  word.caret = 0;
  await run("insert", {
    style: "apa", defaultStyle: true, key: "vale2024",
  }, doc, edit);
  const { fields } = await doc.read();
  assert.deepEqual(fields.slice(0, 2).map(({ text }) => text), ["[1]", "[2]"]);
  assert.match(fields[2].text, /Vale.*Fen/s);
  assert.equal((await run("refresh", {}, doc, edit)).written, 0);
});

test("one revision keeps the added words when the old citation number changes", async () => {
  const word = new Word();
  const doc = document(word.context);
  await run("insert", { style: "ieee", key: "fen2023" }, doc, edit);
  word.main[0].result.insertText("[1 (see also)]", "Replace");
  word.caret = 0;
  const { kept: [stale], stale: message } = await run("insert", { key: "vale2024" }, doc, edit);
  assert.match(message, /see also/);
  assert.equal(stale.original.text, "[1 (see also)]");
  const revise = () => run("revise", {
    field: stale.id, original: stale.original, references: stale.correction.correct.cites,
  }, doc, edit);
  await revise();
  const [, updated] = await citations(doc);
  assert.match(updated.text, /2.*see also/);
  assert.equal(updated.items[0].suffix.trim(), "(see also)");
  await assert.rejects(revise(), { word: "actionCitationChanged" });
});

async function numberedPaper() {
  const word = new Word();
  const doc = document(word.context);
  await run("insert", { style: "ieee", key: "fen2023" }, doc, edit);
  await run("insert", { key: "vale2024" }, doc, edit);
  word.caret = 0;
  return { word, doc, numbers: () => citedFields(word).map((field) => field.result.text) };
}

for (const property of ["code", "text"]) {
  test(`a late change to field ${property} refuses the entire IEEE insertion`, async () => {
    const { word, doc, numbers } = await numberedPaper();
    const [fen, vale] = citedFields(word);
    const before = await doc.read();
    // Change the last edit when Word reloads it after checking the snapshot.
    vale.load = (name) => {
      assert.equal(name, "code");
      if (property === "code") vale.code = fen.code;
      else vale.result.load = (name) => {
        assert.equal(name, "text");
        vale.result.insertText("[2] edited", "Replace");
        delete vale.result.load;
      };
      delete vale.load;
    };
    await assert.rejects(run("insert", { key: "reed2025" }, doc, edit, () => assert.fail("write started")),
      { word: "actionDocumentChanged" });
    const original = before.fields[1].code;
    before.fields[1][property] = property === "code" ? fen.code : "[2] edited";
    assert.deepEqual(await doc.read(), before);
    if (property === "code") {
      // A new reading can distinguish the two. The altered text stays.
      await run("refresh", {}, doc, edit);
      assert.notEqual(vale.code.match(/"citationID":"([^"]+)"/)[1], fen.code.match(/"citationID":"([^"]+)"/)[1]);
      assert.deepEqual(numbers(), ["[1]", "[2]"]);
      vale.code = original;
    }
    await run("insert", { key: "reed2025" }, doc, edit);
    assert.deepEqual(numbers(), ["[1]", "[2]", property === "code" ? "[3]" : "[2] edited"]);
  });
}

test("a citation takes the font around it only where that differs from the paragraph's style", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024" });
  assert.deepEqual(word.main[0].runs, ["", "", "", ""]);
  assert.ok(word.main[0].result.runs.every((run) => !("name" in run.font) && !("size" in run.font)));

  word.font = { name: "A & B Sans", size: 10.5, color: "#1F3864" };
  word.caret = word.main.length;
  await apa(word, "insert", { key: "fen2023" });
  const field = word.main.findLast((item) => item instanceof Field);
  const properties = '<w:rFonts w:ascii="A &#38; B Sans" w:hAnsi="A &#38; B Sans" w:cs="A &#38; B Sans"/><w:color w:val="1F3864"/><w:sz w:val="21"/>';
  assert.deepEqual(field.runs, Array(4).fill(properties));
  for (const run of field.result.runs) {
    assert.deepEqual([run.font.name, run.font.size, run.font.color], ["A & B Sans", 10.5, "#1F3864"]);
  }
});

// Undo in Word restores the citations and leaves the properties.
// The style Ibis writes the document in now, whatever its properties say.
async function settledStyle(word) {
  const { prefs, fields } = await document(word.context).read();
  return documentStyle(await ibis({ app: "word", prefs, fields }));
}

test("undoing a style change in Word brings its style back for the next edit, and redo the new one", async () => {
  const word = new Word();
  const state = () => word.main.filter((item) => item instanceof Field).map((field) => [field.code, field.result.text]);
  const restore = (saved) => word.main.filter((item) => item instanceof Field).forEach((field, at) => {
    field.code = saved[at][0];
    field.result.insertText(saved[at][1], "Replace");
  });
  const styleOf = () => settledStyle(word);
  await apa(word, "insert", { key: "vale2024" });
  word.caret = word.main.length;
  await apa(word, "insert", { key: "fen2023" });
  const before = state();
  const old = await styleOf();
  await run("refresh", { style: "ieee" }, document(word.context), edit);
  const after = state();
  const stored = JSON.stringify(word.properties);
  assert.notDeepEqual(after, before);
  assert.notEqual(await styleOf(), old);

  restore(before);
  assert.equal(JSON.stringify(word.properties), stored);
  assert.equal(await styleOf(), old);
  restore(after);
  assert.match(await styleOf(), /ieee/);

  // A hand edit after Undo, or a new bibliography, keeps the style that came back.
  restore(before);
  assert.equal(await styleOf(), old);
  word.main.at(-1).result.insertText("(Fen, by hand)", "Replace");
  assert.equal(await styleOf(), old);
  word.caret = word.main.length;
  await run("bibliography", {}, document(word.context), edit);
  assert.notEqual(JSON.stringify(word.properties), stored);
  assert.equal(await styleOf(), old);

  // What Zotero stores itself is taken as it is, whatever Ibis remembers.
  await run("refresh", { style: "ieee" }, document(word.context), edit);
  const written = state();
  await run("refresh", { style: "apa" }, document(word.context), edit);
  restore(written);
  assert.match(await styleOf(), /ieee/);
  const whole = word.properties.map(({ value }) => value).join("").replace(/<style id="[^"]*"/, '<style id="http://www.zotero.org/styles/nature"');
  word.properties.splice(1);
  word.properties[0].value = whole;
  assert.match(await styleOf(), /nature/);
});

test("two undone style changes give the first style, and a citation kept by hand never brings one back", async () => {
  const word = new Word();
  const prefs = () => settledStyle(word);
  await apa(word, "insert", { key: "vale2024" });
  const { code, result: { text } } = word.main[0];
  await run("refresh", { style: "ieee" }, document(word.context), edit);
  await run("refresh", { style: "nature" }, document(word.context), edit);
  word.main[0].code = code;
  word.main[0].result.insertText(text, "Replace");
  assert.equal(await prefs(), "apa");

  word.main[0].result.insertText("(Vale, by hand)", "Replace");
  await run("refresh", { style: "apa" }, document(word.context), edit);
  await run("refresh", { style: "ieee" }, document(word.context), edit);
  word.caret = word.main.length;
  await run("insert", { key: "fen2023" }, document(word.context), edit);
  await run("refresh", { style: "nature" }, document(word.context), edit);
  word.main.splice(1);
  assert.equal(await prefs(), "nature");
});

test("deleting the citations keeps the style chosen last", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024" });
  await run("refresh", { style: "ieee" }, document(word.context), edit);
  word.main.splice(0);
  word.caret = 0;
  assert.match((await document(word.context).read()).prefs, /styles\/ieee/);
});

test("an inactive or protected Word window leaves the citation untouched", async () => {
  const word = new Word();
  const doc = document(word.context);
  const target = word.context.document;
  const insert = () => run("insert", { style: "apa", key: "vale2024" }, doc, edit);
  target.activeWindow.isActive = false;
  await assert.rejects(insert());
  target.activeWindow.isActive = true;
  target.protectionType = "AllowOnlyReading";
  await assert.rejects(insert(), { word: "actionProtected" });
  assert.deepEqual(word.main, []);
  assert.deepEqual(word.properties, []);
});

test("the pane's citation of several references keeps each locator, text around it and omitted author", async () => {
  const word = new Word();
  function resolved(id, family, title, year, details) {
    const identity = `urn:ibis:${id.repeat(64)}`;
    const item_data = JSON.stringify({ id: identity, type: "book", title, author: [{ family }], issued: { "date-parts": [[year]] } });
    return { identity, item_data, ...details };
  }
  const result = await apa(word, "insert", { resolvedReferences: [
    resolved("a", "Fen", "Clouds over invented hills", 2023, { prefix: "see", locator: { term: "chapter", value: "3" } }),
    resolved("b", "Vale", "Lanterns of the North", 2024, { locator: { term: "page", value: "8" }, suppress_author: true }),
  ] });
  assert.equal(word.texts()[0], "(see Fen, 2023, Chapter 3; 2024, p. 8)");
  assert.equal(result.claims[0].is, "done");
});

test("the citation language is kept in the document's preferences and back to the style's own", async () => {
  const word = new Word();
  const doc = document(word.context);
  await apa(word, "insert", { key: "vale2024", page: "7" });
  assert.match(word.texts()[0], /p\. 7\)$/);
  await run("language", { locale: "de-DE" }, doc, edit);
  assert.match(word.texts()[0], /S\. 7\)$/);
  assert.equal(documentLanguage(await doc.read()), "de-DE");
  await run("language", { locale: null }, doc, edit);
  assert.match(word.texts()[0], /p\. 7\)$/);
  assert.equal(documentLanguage(await doc.read()), null);
});

test("the Document tab's reference options persist in Word and refresh the bibliography", async () => {
  const html = await readFile(new URL("./taskpane.html", import.meta.url), "utf8");
  const options = [...html.matchAll(/<fluent-checkbox data-document-option="([^"]+)"/g)].map(([, name]) => name);
  assert.deepEqual(options, ["includeUrl", "journalAbbreviations", "delayUpdates"]);
  const [url, journal, delay] = options;
  const word = new Word();
  const doc = document(word.context);
  const set = (option, checked) => run("document-options", { style: "apa", [option]: checked }, doc, edit);
  assert.deepEqual(documentOptions(await doc.read()), { [delay]: false, [url]: false, [journal]: true });
  await set(delay, true);
  assert.equal((documentOptions(await doc.read())).delayUpdates, true);
  await set(delay, false);
  await set(url, true); // A new document can choose this before inserting a citation.
  await apa(word, "insert", { key: "fen2023" });
  await apa(word, "bibliography", {});
  await run("language", { locale: "de-DE" }, doc, edit);
  const bib = () => word.texts().at(-1);
  assert.match(bib(), /https:\/\/example\.org\/clouds/);
  assert.match(bib(), /Journal of Made-up Weather/);
  assert.deepEqual(documentOptions(await doc.read()), { [delay]: false, [url]: true, [journal]: true });

  // APA prints whole journal names, whatever the choice.
  await set(journal, false);
  assert.match(bib(), /Journal of Made-up Weather/);
  assert.match(bib(), /https:\/\/example\.org\/clouds/);
  assert.deepEqual(documentOptions(await doc.read()), { [delay]: false, [url]: true, [journal]: false });
  await set(url, false);
  assert.doesNotMatch(bib(), /https:\/\/example\.org\/clouds/);
  assert.match(bib(), /Journal of Made-up Weather/);
  assert.deepEqual(documentOptions(await doc.read()), { [delay]: false, [url]: false, [journal]: false });
  await set(journal, true);
  assert.match(bib(), /Journal of Made-up Weather/);
  assert.deepEqual(documentOptions(await doc.read()), { [delay]: false, [url]: false, [journal]: true });
  assert.equal(documentLanguage(await doc.read()), "de-DE");
  assert.match((await doc.read()).prefs, /<style\b[^>]*id="http:\/\/www\.zotero\.org\/styles\/apa"/);
});

test("Unlink Citations leaves the text and no fields or preferences", async () => {
  const word = new Word();
  const doc = document(word.context);
  await apa(word, "insert", { key: "vale2024" });
  await apa(word, "bibliography", {});
  const texts = word.texts();
  assert.equal(await unlink(doc, edit), 2);
  assert.deepEqual(word.texts(), texts);
  assert.deepEqual((await doc.read()).fields, []);
  assert.deepEqual(word.properties, []);
});

test("a note style puts each citation in its own footnote, numbered in order", async () => {
  const word = new Word();
  const notes = (command, values) => run(command, { style: "chicago-notes-bibliography", ...values }, document(word.context), edit);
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
  await run("refresh", { style: "chicago-notes-bibliography" }, document(word.context), edit);
  const texts = word.texts();
  assert.equal(texts.length, 4, texts.join(" | "));
  assert.match(texts[0], /^\[1\] Rowan Fen, “Clouds over Invented Hills,”/);
  // "the way (Vale, 2024)" becomes "the way¹", not "the way ¹".
  assert.equal(texts[1], "Lanterns light the way");
  assert.match(texts[2], /^\[2\] Avery Vale, Lanterns of the North/);
  await run("refresh", { style: "apa" }, document(word.context), edit);
  // A citation first in its paragraph gets no space before it.
  assert.deepEqual(word.texts(), ["(Fen, 2023)", "Lanterns light the way", " ", "(Vale, 2024)", "and clouds gather"]);
  assert.ok(word.main.every((item) => !item.notes));
});

/** `Lanterns (Fen, 2023) and (Vale, 2024)` and a bibliography, from here on under Track Changes. */
async function trackedPaper() {
  const word = new Word();
  word.type("Lanterns");
  await apa(word, "insert", { key: "fen2023" });
  word.type(" and");
  await apa(word, "insert", { key: "vale2024" });
  await apa(word, "bibliography", {});
  word.context.document.changeTrackingMode = "TrackAll";
  return word;
}
const restyle = (word, style) => run("refresh", { style }, document(word.context), edit);
const citedFields = (word) => word.main.flatMap((item) => item.notes ?? [item]).filter((item) => item instanceof Field);

test("a failed tracked change read stops a restyle before any write", async () => {
  const word = await trackedPaper();
  const before = word.texts();
  citedFields(word)[0].result.getReviewedText = () => { throw new Error("review unavailable"); };
  await assert.rejects(restyle(word, "chicago-notes-bibliography"));
  assert.deepEqual(word.texts(), before);
});

test("a missing reviewed value stops a restyle before any write", async () => {
  const word = await trackedPaper();
  const before = word.texts();
  citedFields(word)[0].result.getReviewedText = () => ({});
  await assert.rejects(restyle(word, "chicago-notes-bibliography"));
  assert.deepEqual(word.texts(), before);
});

test("under Track Changes a restyle, a refresh and an insertion leave one of each citation, and tracking on", async () => {
  const word = await trackedPaper();
  const before = word.texts();
  await restyle(word, "chicago-notes-bibliography");
  assert.equal(word.main.filter((item) => item.notes).length, 2);
  assert.ok([...word.main, ...citedFields(word)].every((item) => !item.inserted && !item.deleted));
  await restyle(word, "apa");
  assert.equal(word.texts().join(""), before.join(""));
  await apa(word, "insert", { key: "fen2023" });
  // What the person adds is theirs to see and to reject; what follows from it is not.
  assert.equal(citedFields(word).length, 4);
  assert.deepEqual(citedFields(word).filter((field) => field.inserted).map(({ result }) => result.text), ["(Fen, 2023)"]);
  assert.equal(citedFields(word).filter((field) => field.code.includes("ZOTERO_BIBL")).length, 1);
  assert.equal(word.context.document.changeTrackingMode, "TrackAll");
});

test("under Track Changes a deleted citation stays deleted, and an inserted one stays the person's insertion", async () => {
  const word = await trackedPaper();
  const [fen, vale] = citedFields(word);
  fen.delete();
  vale.inserted = true;
  const { fields } = await document(word.context).read();
  assert.equal(fields.length, 2);
  await restyle(word, "chicago-notes-bibliography");
  assert.ok(fen.deleted && word.main.includes(fen));
  assert.equal(fen.result.text, "(Fen, 2023)");
  assert.equal(fields.some(({ text }) => text.includes("Fen")), true, "the list changes only with the restyle");
  assert.doesNotMatch(word.texts().at(-1), /Fen/);
  assert.ok(word.main.includes(vale) && vale.inserted);
  assert.equal(word.main.filter((item) => item.notes).length, 0);
  await restyle(word, "apa");
  assert.deepEqual(citedFields(word).map((field) => [Boolean(field.deleted), field.inserted]), [[true, false], [false, true], [false, false]]);
});

// What a person can put in a citation, by the list every writing app is held to.
const planted = {
  comment: (field) => { field.comment = "Check this name"; },
  link: (field) => { field.link = "https://example.org/"; },
  picture: (field) => { field.result.inlinePictures = { load() { return this; }, items: [{}] }; },
  note: (field) => { field.result.footnotes = { load() { return this; }, items: [{}] }; },
  revision: (field) => { field.partly = { Current: field.result.text, Original: `${field.result.text} draft` }; },
};

test("what a person put in a citation or bibliography stays while the style changes, and is named", async () => {
  const { about, ...list } = JSON.parse(await readFile(new URL("../../fixtures/held.json", import.meta.url), "utf8"));
  assert.ok(about);
  for (const [cause, { except }] of Object.entries(list)) {
    if (except?.word) continue;
    for (const place of ["body", "list"]) {
      const word = new Word();
      const doc = document(word.context);
      await apa(word, "insert", { key: "fen2023" });
      if (place === "list") await apa(word, "bibliography", {});
      const field = citedFields(word).at(-1);
      const before = field.result.text;
      planted[cause](field);
      const { kept } = await restyle(word, "ieee");
      assert.equal(field.result.text, before, `${cause} in ${place}`);
      assert.ok(kept.some((item) => item.reason === "held" && item.cause === cause), `${cause} in ${place}`);
      for (const key of ["comment", "link", "partly"]) delete field[key];
      for (const key of ["inlinePictures", "footnotes"]) delete field.result[key];
      await run("refresh", {}, doc, edit);
      assert.match(field.result.text, /\[1\]/, `${cause} in ${place}`);
    }
  }
});

test("the chosen style waits for a held citation and survives the decision", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "fen2023" });
  const [fen] = citedFields(word);
  fen.partly = { Current: "(Fen, 2023)", Original: "(Fen, draft 2023)" };
  await restyle(word, "ieee");
  assert.equal(fen.result.text, "(Fen, 2023)");
  delete fen.partly;
  await run("refresh", {}, document(word.context), edit);
  assert.equal(fen.result.text, "[1]");
});

test("a citation held after the write proves the result but cannot be overwritten", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "fen2023" });
  const [fen] = citedFields(word);
  const doc = document(word.context);
  await run("refresh", { style: "ieee" }, { ...doc, async apply(...args) {
    await doc.apply(...args);
    fen.partly = { Current: "[1]", Original: "draft" };
  } }, edit);
  await restyle(word, "apa");
  assert.equal(fen.result.text, "[1]");
});

test("a citation with a tracked change inside is left alone and named until the change is decided", async () => {
  const word = await trackedPaper();
  const [fen, vale] = citedFields(word);
  fen.partly = { Current: "(Fen, 2023)", Original: "(Fen, draft 2023)" };
  vale.partly = { Current: "(Vale, 2024)", Original: "(Vale, 2024)" };
  const before = fen.result.text;
  const surveyed = await survey(document(word.context));
  let sent;
  await reviewCitations("word", surveyed, (_, params) => { sent = params.fields; return { fields: [{}, {}, {}] }; });
  assert.deepEqual(sent.map(({ held }) => held), [true, undefined, undefined]);
  for (const style of ["chicago-notes-bibliography", "ieee"]) {
    const { kept } = await run("refresh", { style, defaultStyle: false }, document(word.context), edit);
    assert.deepEqual(kept.map(({ reason }) => reason), ["held"], style);
    assert.equal(kept[0].cause, "revision");
    assert.equal(fen.result.text, before);
    assert.ok(word.main.includes(fen), "it stays in the text");
  }
  // Inserted by the person, with a co-author's deletion inside.
  fen.partly = { Current: "(Fen)", Original: "" };
  assert.equal((await document(word.context).read()).fields[0].held, true);
  delete fen.partly;
  await restyle(word, "apa");
  assert.equal(fen.result.text, "(Fen, 2023)");
});

test("under Track Changes, what the person decides about a citation or the bibliography can be accepted or rejected", async () => {
  const first = async (word) => (await document(word.context).read()).fields[0];
  const page = async (word) => {
    const original = await first(word);
    await run("revise", { field: original.id, original, references: [keeps(0, "41")] }, document(word.context), edit);
  };
  const restore = async (word) => {
    const original = await first(word);
    await run("restore", { field: original.id, original }, document(word.context), edit);
  };
  const leaveOut = async (word) => {
    const { original, entries } = await run("review-bibliography", {}, document(word.context), edit);
    await run("edit-bibliography", { original, uri: entries[0][0], text: "" }, document(word.context), edit);
  };
  const notes = "chicago-notes-bibliography";
  for (const [decide, style, other] of [[page, "apa", notes], [restore, "apa", notes], [leaveOut, "apa", notes], [page, notes, "apa"]]) {
    const word = await trackedPaper();
    if (style !== "apa") await restyle(word, style);
    if (decide === restore) citedFields(word)[0].result.runs = [{ text: "(Fen, by hand)", font: {} }];
    const without = (state) => citedFields(word).filter((field) => !field[state]).map(({ result }) => result.text);
    const before = without();
    await decide(word);
    const changed = () => citedFields(word).filter((field) => field.inserted || field.deleted).map((field) => [Boolean(field.deleted), field.inserted]);
    assert.deepEqual(changed(), [[true, false], [false, true]], `${style} ${decide.name}`);
    assert.deepEqual(without("inserted"), before, "rejected, the old one is back");
    const accepted = without("deleted");
    assert.equal(accepted.filter((text, at) => text !== before[at]).length, 1);
    assert.equal((await document(word.context).read()).fields.length, 3, "the old one no longer counts");
    assert.equal(word.context.document.changeTrackingMode, "TrackAll");
    // Another style before the review loses neither of the two.
    await restyle(word, other);
    assert.deepEqual(changed().map(([deleted]) => deleted).sort(), [false, true], `${style} ${decide.name}, then ${other}`);
  }
});

test("Track Changes goes on again when Word stops a change", async () => {
  // A style that moves the citations, and one that only rewrites them.
  for (const style of ["chicago-notes-bibliography", "modern-language-association"]) {
    const word = await trackedPaper();
    const { sync } = word.context;
    let mode = "TrackAll";
    let stopped = false;
    const asked = [];
    Object.defineProperty(word.context.document, "changeTrackingMode", { get: () => mode, set: (value) => { asked.push(mode = value); } });
    word.context.sync = async () => {
      if (!stopped && asked.includes("Off")) {
        // Word carried out this step as far as turning it off.
        stopped = true;
        mode = "Off";
        throw new Error("Word stopped");
      }
      return sync();
    };
    await assert.rejects(restyle(word, style));
    assert.deepEqual([stopped, mode], [true, "TrackAll"], style);
  }
});

test("two citations side by side stay apart through a note style and back", async () => {
  const word = new Word();
  word.type("Lanterns light the way");
  await apa(word, "insert", { key: "fen2023" });
  await apa(word, "insert", { key: "vale2024" });
  word.type(" and clouds gather");
  const text = "Lanterns light the way (Fen, 2023) (Vale, 2024) and clouds gather";
  assert.equal(word.texts().join(""), text);
  await run("refresh", { style: "chicago-notes-bibliography" }, document(word.context), edit);
  assert.equal(word.main.filter((item) => item.notes).length, 2);
  await run("refresh", { style: "apa" }, document(word.context), edit);
  assert.equal(word.texts().join(""), text);
});

test("a note's own prose keeps its citation, and a note of citations alone leaves nothing", async () => {
  const word = new Word();
  const doc = () => document(word.context);
  word.type("Lanterns light the way");
  await run("insert", { style: "chicago-notes-bibliography", key: "fen2023" }, doc(), edit);
  await run("insert", { style: "chicago-notes-bibliography", key: "vale2024" }, doc(), edit);
  const [first, second] = word.main.filter((item) => item.notes);
  // A person put both citations in the first note, and wrote around another in the second.
  const moved = second.notes[0];
  const copy = Object.assign(new Field(first.notes), { code: moved.code.replace(/"citationID":"\w+"/, '"citationID":"invented"') });
  copy.result.runs = structuredClone(moved.result.runs);
  first.notes.push(new TextRange(first.notes, ";"), copy);
  second.notes.unshift(new TextRange(second.notes, "See"));
  second.notes.push(new TextRange(second.notes, "for contrast."));
  await run("refresh", { style: "apa" }, doc(), edit);
  assert.deepEqual(word.texts(), ["Lanterns light the way", " ", "(Fen, 2023)", " ", "(Vale, 2024)", "[1] See (Vale, 2024) for contrast."]);
  // An explanatory note is an ordinary place to cite in this style.
  await run("refresh", {}, doc(), edit);
  assert.equal(second.notes.length, 3);
});

test("a note someone writes in while Ibis plans the move is left alone", async () => {
  const word = new Word();
  word.type("Lanterns");
  await run("insert", { style: "chicago-notes-bibliography", key: "vale2024" }, document(word.context), edit);
  const [note] = word.main.filter((item) => item.notes);
  const before = note.notes[0].result.text;
  const busy = during("convert", () => note.notes.push(new TextRange(note.notes, "See also the maps.")));
  await assert.rejects(run("refresh", { style: "apa" }, document(word.context), busy), /changed/);
  assert.deepEqual(word.texts(), ["Lanterns", `[1] ${before} See also the maps.`]);
});

/** A document with two citations, one of them after a bracket, and a list, in APA. */
async function cited() {
  const word = new Word();
  const cite = (key) => run("insert", { style: "apa", key }, document(word.context, planOnce), edit);
  word.type("Lanterns light the way");
  await cite("fen2023");
  word.type(" and clouds gather (");
  await cite("vale2024");
  return word;
}

const NOTES = { style: "chicago-notes-bibliography" };

test("restyling a paper takes the same number of Word round trips as one citation", async () => {
  async function roundTrip(count) {
    const word = new Word();
    for (let i = 0; i < count; i++) {
      word.type("Evidence");
      await run("insert", { style: "apa", key: "vale2024", page: String(i + 1) }, document(word.context, planOnce), edit);
    }
    const before = word.texts().join("");
    let syncs = 0;
    word.context.sync = async () => { syncs++; };
    await restyle(word, NOTES.style);
    const into = syncs;
    const notes = word.main.filter((item) => item.notes);
    assert.equal(notes.length, count);
    for (const note of notes) {
      const compare = note.reference.compareLocationWith;
      note.reference.compareLocationWith = (other) => {
        assert.ok(!other.owner.notes, "footnotes are already in document order");
        return compare(other);
      };
    }
    syncs = 0;
    await restyle(word, "apa");
    assert.equal(word.texts().join(""), before);
    return [into, syncs];
  }
  // Read back fields and preferences once, including the new note story.
  assert.deepEqual(await roundTrip(5), [24, 23]);
  assert.deepEqual(await roundTrip(1), [24, 23]);
});

test("a failed field insertion withdraws its empty footnote but leaves an annotated note", async () => {
  for (const comment of [false, true]) {
    const word = new Word();
    const make = word.noteAt.bind(word);
    word.noteAt = at => {
      const note = make(at);
      if (comment) note.comment = "Keep this";
      const get = note.body.getRange;
      note.body.getRange = where => {
        if (where === "Start") throw Error("Field refused");
        return get(where);
      };
      return note;
    };
    await assert.rejects(run("insert", { ...NOTES, key: "fen2023" }, document(word.context, planOnce), edit));
    assert.equal(word.main.filter(item => item.notes).length, Number(comment));
  }
});

test("a missed read after moving a citation retries the read alone", async () => {
  const word = await cited();
  const before = word.texts();
  for (const style of [NOTES.style, "apa"]) {
    const doc = document(word.context);
    let moves = 0, miss = false;
    await run("refresh", { style }, {
      ...doc,
      async convert(...args) {
        await doc.convert(...args);
        moves++;
        if (style === "apa") throw Error("Lost reply");
        miss = true;
      },
      async read() {
        if (miss) {
          miss = false;
          throw Error("Word is busy");
        }
        return doc.read();
      },
    }, edit);
    assert.equal(moves, 1);
    assert.equal(citedFields(word).length, 2);
  }
  assert.equal(word.texts().join(""), before.join(""));
});

test("a restyle that loses Ibis leaves the document as it was or says how to go back", async () => {
  for (let answers = 0; ; answers++) {
    assert.ok(answers < 50, "the restyle never finished");
    const word = await cited();
    const before = word.texts();
    let left = answers;
    const dying = (message) => left-- > 0 ? edit(message) : Promise.reject(new Error("Ibis is gone"));
    const error = await run("refresh", NOTES, document(word.context, planOnce), dying).then(() => null, (error) => error);
    if (!error) {
      assert.equal(word.main.filter((item) => item.notes).length, 2);
      assert.equal(answers, 7, "the logbook confirmed the final reading");
      return;
    }
    // Read, places and the whole change. After that Word has begun to move.
    if (answers < 3) {
      assert.match(error.message, /Ibis is gone/);
      assert.deepEqual(word.texts(), before, `after ${answers} answers`);
    } else assert.equal(error.word, "actionHalfway");
  }
});

test("a restyle that Word stops at any point is undone, finished or says how to go back", async () => {
  const outcomes = new Set();
  for (let syncs = 0; ; syncs++) {
    assert.ok(syncs < 200, "the restyle never finished");
    const word = await cited();
    const before = word.texts();
    let left = syncs;
    word.context.sync = async () => { if (left-- === 0) throw new Error("Word is busy"); };
    const error = await run("refresh", NOTES, document(word.context, planOnce), edit).then(() => null, (error) => error);
    if (!error) {
      assert.equal(word.main.filter((item) => item.notes).length, 2);
      if (left >= 0) break;
      outcomes.add("finished");
    } else if (error.word === "actionHalfway") {
      assert.match(error.message, /Choose Undo until/);
      outcomes.add("told");
    } else {
      assert.match(error.message, /Word is busy/);
      assert.deepEqual(word.texts(), before, `after ${syncs} steps`);
      outcomes.add("unchanged");
    }
  }
  assert.ok(outcomes.has("told") && outcomes.has("unchanged"), [...outcomes].join());
});

test("a partial revision exposed by a move stops the whole formatting pass", async () => {
  const word = await cited();
  const doc = document(word.context);
  let moved;
  const convert = async (...args) => {
    await doc.convert(...args);
    moved = word.texts();
    const field = word.main.filter((item) => item.notes).at(-1).notes[0];
    field.partly = { Original: "edited", Current: field.result.text };
  };
  await assert.rejects(run("refresh", NOTES, { ...doc, convert }, edit), { word: "actionHalfway" });
  assert.deepEqual(word.texts(), moved);
});

test("a blank note that Word leaves behind is not called unchanged", async () => {
  const word = await cited();
  const doc = document(word.context);
  const convert = async () => {
    word.context.document.getSelection().insertFootnote("");
    throw new Error("Word is busy");
  };
  await assert.rejects(run("refresh", NOTES, { ...doc, convert }, edit), { word: "actionHalfway" });
});

test("a refused bibliography never leaves a field or a heading", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024" });
  const before = word.texts();
  const interrupted = async message => {
    const answer = await edit(message);
    if (answer.step?.do === "write") throw Error("disconnected");
    return answer;
  };
  await assert.rejects(run("bibliography", {}, document(word.context), interrupted), /disconnected/);
  assert.deepEqual(word.texts(), before);
  assert.deepEqual(word.titles ?? [], []);
});

test("a reference Ibis cannot find leaves no empty field or footnote", async () => {
  for (const style of ["apa", "chicago-notes-bibliography"]) {
    const word = new Word();
    await assert.rejects(run("insert", { style, key: "absent" }, document(word.context), edit), /refused/);
    assert.deepEqual(word.main, [], style);
  }
});

test("a document changed while Ibis works is left as it is", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024" });
  const busy = during("project", () => { word.main[0].result.runs = [{ text: "(Vale, as I put it)", font: {} }]; });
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
      word.main[2].result.insertText(manual, "Replace");
      return doc.apply(snapshot, answer);
    },
  };
  await assert.rejects(run("refresh", { style: "ieee" }, edited, edit), /changed/);
  const now = await doc.read();
  assert.equal(now.prefs, original.prefs);
  assert.deepEqual(now.fields, [original.fields[0], { ...original.fields[1], text: manual }]);
});

test("a shifted bibliography insertion cannot overwrite a citation", async () => {
  const word = new Word();
  const doc = document(word.context);
  await apa(word, "insert", { key: "vale2024" });
  const [citation] = (await doc.read()).fields;
  const shifted = {
    ...doc,
    async project(...args) {
      const id = await doc.project(...args);
      word.caret = 0;
      const added = word.context.document.getSelection().insertOoxml(FIELD_XML, "End").fields.getFirst();
      added.code = " PRINTDATE ";
      return id;
    },
  };
  await assert.rejects(run("bibliography", {}, shifted, edit), /changed/);
  assert.deepEqual((await doc.read()).fields, [{ ...citation, id: "b2" }]);
});

test("a stopped bibliography preserves text added while planning", async () => {
  const word = new Word();
  const text = "An invented edit";
  await apa(word, "insert", { key: "vale2024" });
  let reads = 0;
  const typing = during("read", () => { if (++reads === 2) word.main.at(-1).result.insertText(text, "Replace"); });
  await assert.rejects(run("bibliography", {}, document(word.context), typing), /changed/);
  assert.equal(word.texts().at(-1), text);
});

test("moving the selection during the style check leaves Word untouched", async () => {
  const word = new Word();
  word.type("First paragraph.");
  const doc = document(word.context);
  const moved = during("project", () => { word.caret = 0; });
  const beginWrite = () => assert.fail("the selection moved before insertion");
  await assert.rejects(run("insert", { style: "apa", key: "vale2024" }, doc, moved, beginWrite), /changed/);
  assert.deepEqual(word.texts(), ["First paragraph."]);
  assert.deepEqual(word.properties, []);
});

// PowerPoint writes at the selection. Both hosts keep the file's add-in settings.
class Slides {
  constructor() {
    this.put = [];
    this.values = {};
    this.refuse = false;
    this.refuseSave = false;
    const done = (callback, value) => callback({ status: "succeeded", value });
    this.office = {
      AsyncResultStatus: { Succeeded: "succeeded", Failed: "failed" },
      CoercionType: { Text: "text" },
      context: {
        document: {
          setSelectedDataAsync: (data, _options, callback) => {
            if (this.refuse) return callback({ status: "failed", error: { message: "No selection" } });
            this.put.push(String(data));
            return done(callback);
          },
          settings: {
            get: (name) => this.values[name] ?? null,
            set: (name, value) => { this.values[name] = JSON.parse(JSON.stringify(value)); },
            saveAsync: (callback) => this.refuseSave ? callback({ status: "failed" }) : done(callback),
          },
        },
      },
    };
  }

  // `before` is the text before the cursor; `keep`, a cell's own text.
  doc(before = "", keep = "") {
    return textDocument(this.office, {
      nowhere: "Click where the citation goes.", unsaved: "Not noted.", around: async () => ({ before, keep }),
    });
  }
}

test("a plain-text grant is written once even without a field or ledger", async () => {
  const sheet = new Slides();
  let starts = 0;
  await sheet.doc("See", "See").type("(Vale, 2024)", () => starts++);
  assert.deepEqual(sheet.put, ["See (Vale, 2024)"]);
  assert.equal(starts, 1);
  assert.deepEqual(sheet.values, {});
});

test("copies in a caption and note can change style and be undone independently", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "fen2023" });
  const original = word.main[0];
  const paste = story => {
    const field = Object.assign(new Field(story), { code: original.code });
    field.result.runs = structuredClone(original.result.runs);
    story.push(field);
    return field;
  };
  word.paragraph("Figure 1. ");
  const caption = paste(word.main);
  const note = word.noteAt(word.main.length);
  note.notes.push(new TextRange(note.notes, "See "));
  paste(note.notes);
  await apa(word, "refresh");
  const ids = () => citedFields(word).map(f => f.code.match(/"citationID":"([^"]+)"/)[1]);
  assert.equal(new Set(ids()).size, 3);
  const before = word.texts();
  await restyle(word, "ieee");
  caption.delete();
  await apa(word, "undo");
  before.splice(2, 1);
  assert.deepEqual(word.texts(), before);
});

test("three Ibis Undos restore the exact fields before each change", async () => {
  const word = new Word();
  const read = async () => {
    const { fields, prefs } = await document(word.context).read();
    return { fields, prefs: prefs.replace(/<pref name="ibisStep" [^>]*\/>/, "") };
  };
  await apa(word, "insert", { key: "fen2023" });
  const one = await read();
  await apa(word, "insert", { key: "vale2024" });
  const two = await read();
  await run("refresh", { style: "ieee" }, document(word.context), edit);
  const three = await read();
  await run("refresh", { style: "chicago-notes-bibliography" }, document(word.context), edit);
  assert.equal((await read()).fields[0].note, 1);
  for (const expected of [three, two, one]) {
    const result = await apa(word, "undo");
    assert.equal(result.claims[0].is, "taken-back", result.warning);
    assert.deepEqual(await read(), expected);
  }
});

test("Undo names a hand edit without writing anything over it", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "fen2023" });
  word.main[0].result.insertText("Fen, with a note", "Replace");
  const result = await apa(word, "undo");
  assert.equal(result.claims[0].is, "changed");
  assert.equal(result.claims[0].spot, "(Fen, 2023)");
  assert.ok(result.warning.includes(result.claims[0].spot));
  assert.equal(word.main[0].result.text, "Fen, with a note");
});

test("Undo reads back the citation it removes and keeps words added since", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "fen2023" });
  word.main.push("Later");
  const result = await apa(word, "undo");
  assert.equal(result.claims[0].is, "taken-back");
  assert.equal((await document(word.context).read()).fields.length, 0);
  assert.equal(word.main.at(-1), "Later");
});

test("PowerPoint takes citations as text, numbered on across the file, and their reference list", async () => {
  const slides = new Slides();
  const ieee = (command, values, doc = slides.doc()) => run(command, { style: "ieee", defaultStyle: true, ...values }, doc, edit);
  await ieee("insert", { key: "fen2023", page: "3" }, slides.doc("Mapped"));
  await ieee("insert", { key: "vale2024" });
  await ieee("insert", { key: "fen2023" });
  // PowerPoint leaves what went in selected, so each insert settles past it.
  const settled = [];
  const settle = async (text, options) => { settled.push([text, options]); };
  await ieee("bibliography", {}, textDocument(slides.office, { around: async () => ({ before: "", keep: "", settle }) }));
  assert.deepEqual(slides.put.slice(0, 3), [" [1, p. 3]", "[2]", "[1]"]);
  assert.match(slides.put[3], /^\[1\]\sR\. Fen, .*\n\[2\]\sA\. Vale, /);
  assert.deepEqual(settled, [[slides.put[3], { space: false }]]);
  // The reference list is not kept: the next one lists the same works.
  assert.equal(slides.values["ibis-fields"].fields.length, 3);
});

test("Excel puts a reference list one entry to a cell, and a quotation with its citation in one", async () => {
  const sheet = new Slides();
  const inCell = (keep = "") => textDocument(sheet.office, { cell: async () => ({
    before: keep,
    keep,
    write(lines, beginWrite) {
      beginWrite?.();
      sheet.put.push(lines);
    },
  }) });
  const doc = inCell();
  await doc.quote("“The harbour was charted.”");
  await run("insert", { style: "apa", key: "vale2024", page: "1" }, doc, edit);
  await run("insert", { style: "apa", defaultStyle: true, key: "fen2023" }, inCell("Charted in"), edit);
  await run("bibliography", { style: "apa", defaultStyle: true }, inCell(), edit);
  assert.deepEqual(sheet.put[0], ["“The harbour was charted.” (Vale, 2024, p. 1)"]);
  assert.deepEqual(sheet.put[1], ["Charted in (Fen, 2023)"]);
  assert.equal(sheet.put[2].length, 2);
  assert.match(sheet.put[2][0], /^Fen, R\. \(2023\)/);
});

test("PowerPoint keeps no record of a citation it could not place", async () => {
  const slides = new Slides();
  slides.refuse = true;
  await assert.rejects(run("insert", { style: "apa", key: "vale2024" }, slides.doc(), edit), /Click where the citation goes/);
  assert.equal(slides.values["ibis-fields"], undefined);
});

test("PowerPoint confirms inserted text when saving its citation history fails", async () => {
  const slides = new Slides();
  slides.refuseSave = true;
  const doc = slides.doc();
  const result = await run("insert", { style: "apa", key: "vale2024" }, doc, edit);
  assert.equal(result.written, 1);
  assert.equal(result.warning, "Not noted.");
  assert.deepEqual(slides.put, ["(Vale, 2024)"]);
  assert.equal((await doc.read()).fields.length, 1);
});

test("other reference managers' citations are counted by app and left alone", () => {
  assert.deepEqual(
    otherManagers([
      " ADDIN ZOTERO_ITEM CSL_CITATION {} ",
      " ADDIN CSL_CITATION {\"citationItems\":[]}",
      " ADDIN CSL_CITATION {} ",
      " ADDIN EN.CITE <EndNote></EndNote>",
      " ADDIN EN.REFLIST ",
      " HYPERLINK \"https://example.org\" ",
    ]),
    { Mendeley: 2, EndNote: 1 },
  );
});

test("the engine deadline includes a stalled response body", async () => {
  const { engineCall, TimedOut } = await import("./client.mjs");
  const send = async (signal) => ({
    json: () => new Promise((_, reject) => signal.addEventListener("abort", () => reject(signal.reason))),
  });
  await assert.rejects(engineCall("fields", {}, send, "Unavailable", 25), TimedOut);
});

test("bibliography edits use the reviewed field and reject a changed document", async () => {
  const word = new Word();
  const doc = document(word.context);
  await apa(word, "insert", { key: "vale2024" });
  await apa(word, "bibliography", {});
  const review = await run("review-bibliography", {}, doc, edit);
  const values = { ...review, uri: review.entries[0][0], text: "A corrected entry" };
  await run("edit-bibliography", values, doc, edit);
  assert.equal(word.texts().at(-1), values.text);
  await assert.rejects(run("edit-bibliography", values, doc, edit), /document changed/i);
});

test("undoing Unlink Citations brings the citation language back too", async () => {
  const word = new Word();
  const doc = document(word.context);
  await apa(word, "insert", { key: "vale2024", page: "7" });
  await run("language", { locale: "de-DE" }, doc, edit);
  const linked = [...word.main];
  await unlink(doc, edit);
  // Word's Undo brings back the fields, never the document properties.
  word.main.splice(0, word.main.length, ...linked);
  word.caret = word.main.length;
  assert.match(word.texts()[0], /S\. 7\)$/);
  await run("insert", { style: "apa", defaultStyle: true, key: "fen2023" }, doc, edit);
  assert.match(word.texts()[0], /S\. 7\)$/);
});

test("a style change undone, saved and reopened does not come back with the next citation", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024" });
  const { code, result: { text } } = word.main[0];
  await run("refresh", { style: "ieee" }, document(word.context), edit);
  // Word's Undo brings back the field and leaves the properties.
  word.main[0].code = code;
  word.main[0].result.insertText(text, "Replace");
  // A pane opened later, or the desktop picker, has none of this pane's memory.
  const later = await import("./office.mjs?reopened");
  const doc = later.document(word.context, (request) => call(executable, [], "placement", request));
  word.caret = word.main.length;
  await run("insert", { style: "apa", defaultStyle: true, key: "fen2023" }, doc, edit);
  assert.equal(word.texts()[0], text);
});

// Word gives inserted text the look of the text it replaces or follows. That
// is why Ibis turns italic and bold off for every plain run. The stand-in above
// starts every run plain, so these tests put Word's own rule in its place.
function takeOnFormatting(t) {
  const insertText = Result.prototype.insertText;
  t.mock.method(Result.prototype, "insertText", function (text, where) {
    const font = { ...(where === "Replace" ? this.runs[0] : this.runs.at(-1))?.font };
    const part = insertText.call(this, text, where);
    part.font.set(font);
    return part;
  });
}

test("raised numbers side by side stay apart, and one stands right after its word", async () => {
  const word = new Word();
  const cite = async (key) => {
    word.caret = word.main.length;
    await run("insert", { style: "nature", key }, document(word.context), edit);
  };
  word.type("in 2020");
  await cite("vale2024");
  await cite("fen2023");
  assert.deepEqual(word.texts(), ["in 2020", "1", " ", "2"]);
  word.type(" and 2");
  await cite("vale2024");
  assert.deepEqual(word.texts().slice(4), [" and 2", "1"]);
});

test("text deleted under Track Changes does not count before a new citation", async () => {
  const word = new Word();
  word.type("Seen (");
  word.type("often").deleted = true;
  word.caret = word.main.length;
  await apa(word, "insert", { key: "vale2024" });
  assert.deepEqual(word.texts(), ["Seen (", "often", "(Vale, 2024)"]);
});

test("a restyle from a superscript style to APA leaves no raised text", async (t) => {
  takeOnFormatting(t);
  const word = new Word();
  await run("insert", { style: "nature", key: "vale2024" }, document(word.context), edit);
  assert.deepEqual(word.main[0].result.runs.map(({ font }) => font.superscript), [true]);
  await run("refresh", { style: "apa" }, document(word.context), edit);
  assert.equal(word.texts()[0], "(Vale, 2024)");
  assert.ok(word.main[0].result.runs.every(({ font }) => !font.superscript), "(Vale, 2024) is still superscript");
});

test("a title with a subscript lowers only its own characters in the bibliography", async (t) => {
  takeOnFormatting(t);
  const word = new Word();
  const chemistry = join(folder, "chemistry.bib");
  await writeFile(chemistry, "@article{fen2023, author = {Fen, Rowan}, title = {Invented CO$_2$ over the hills}, journal = {Journal of Made-up Weather}, year = {2023}}\n"
    + "@book{vale2024, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}}\n");
  const { engine: ask, close } = await stepping(executable, ["--file", chemistry]);
  t.after(close);
  await run("insert", { style: "apa", key: "fen2023" }, document(word.context), ask);
  await run("insert", { key: "vale2024" }, document(word.context), ask);
  await run("bibliography", {}, document(word.context), ask);
  const lowered = word.main.at(-1).result.runs.filter(({ font }) => font.subscript).map(({ text }) => text);
  assert.deepEqual(lowered, ["2"]);
});

test("a bibliography corrected by hand can be brought back under Ibis", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024" });
  await apa(word, "bibliography", {});
  const list = word.main.at(-1);
  list.result.insertText(list.result.text.replace("Imaginary Press", "Imaginary Press, Oslo"), "Replace");
  word.caret = 0;
  const inserted = await apa(word, "insert", { key: "fen2023" });
  assert.equal(inserted.listKept, true, "the pane says that the list lacks the new work");
  assert.match(list.result.text, /Oslo/);
  assert.doesNotMatch(list.result.text, /Fen/, "the person's wording is kept");
  const doc = document(word.context);
  const review = await run("review-bibliography", {}, doc, edit);
  assert.equal(review.listKept, true);
  const { list: field } = await survey(doc);
  await run("restore", { field: field.id, original: field }, doc, edit);
  assert.match(list.result.text, /Fen/);
  assert.doesNotMatch(list.result.text, /Oslo/);
  assert.equal((await run("refresh", {}, doc, edit)).listKept, undefined);
});

test("a damaged citation stops a dependent insert before Word changes", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024" });
  const field = word.main.find((item) => item instanceof Field);
  field.code = field.code.slice(0, 120);
  const before = field.code;
  word.caret = word.main.length;
  await assert.rejects(apa(word, "insert", { key: "fen2023" }), /Vale.*2024.*Swap/);
  assert.equal(field.code, before);
  assert.deepEqual(word.main.filter((item) => item instanceof Field), [field]);
});

test("a refused refresh names the citation that stopped it", async () => {
  const word = new Word();
  const doc = document(word.context);
  await apa(word, "insert", { key: "fen2023" });
  word.caret = word.main.length;
  await apa(word, "insert", { key: "vale2024", page: "7" });
  const fields = word.main.filter((item) => item instanceof Field);
  fields[1].code = `${fields[1].code.slice(0, 120)} `;
  const ask = () => run("refresh", {}, doc, edit);
  await assert.rejects(ask(), ({ values }) => {
    assert.deepEqual(values, { reason: "unreadable-field", field: "b2", citation: "(Vale, 2024, p. 7)" });
    return true;
  });
  // Cited anew, it is whole again, and the document can be refreshed.
  const [, damaged] = await citations(doc);
  assert.ok(damaged.damaged && damaged.items.length === 1 && damaged.items[0].missing);
  await run("edit", { field: "b2", original: damaged, key: "vale2024" }, doc, edit);
  assert.equal((await citations(doc))[1].text, "(Vale, 2024)");
  assert.deepEqual((await ask()).kept, []);
  // Two at once: either can go first, and the answer names the one still to do.
  for (const field of fields) field.code = `${field.code.slice(0, 120)} `;
  const swap = async (at) => run("edit", { field: `b${at + 1}`, original: (await citations(doc))[at], key: "fen2023" }, doc, edit);
  assert.equal((await swap(1)).damaged, fields[0].result.text);
  assert.equal((await swap(0)).damaged, undefined);
  assert.deepEqual((await citations(doc)).map(({ text }) => text), ["(Fen, 2023)", "(Fen, 2023)"]);
});

test("a caret in a footnote is not called a document that changed", async () => {
  const word = new Word();
  const selection = word.context.document.getSelection;
  word.context.document.getSelection = () => {
    const at = selection();
    return { ...at, getRange: (where) => ({ ...at.getRange(where), parentBody: { load() {}, type: "Footnote" } }) };
  };
  await assert.rejects(run("insert", { style: "chicago-notes-bibliography", key: "vale2024" }, document(word.context), edit),
    { word: "actionSelection" });
});

test("a kept citation keeps red 16-point Garamond and italics through a restyle", async () => {
  const word = new Word();
  await apa(word, "insert", { key: "vale2024" });
  const { result } = word.main[0];
  result.insertText("see ", "Replace");
  result.insertText("Lanterns & <Co>", "End").font.set({ italic: true, size: 16, name: "Garamond", color: "#FF0000" });
  const look = structuredClone(result.runs);
  await restyle(word, NOTES.style);
  assert.deepEqual(citedFields(word)[0].result.runs, look);
  await restyle(word, "apa");
  assert.deepEqual(citedFields(word)[0].result.runs, look);
});

test("an installed style keeps its local identity until Zotero changes the style", async () => {
  const local = "custom-0123456789abcdef0123456789abcdef";
  const url = "http://www.zotero.org/styles/apa";
  const prefs = `<style id="${url}" ibisSource="${url}" ibisStyle="${local}"/>`;
  assert.equal(documentStyle({ prefs }), local);
  assert.equal(documentStyle({ prefs: prefs.replace("/apa", "/ieee") }), "ieee");
  const word = await cited();
  const before = word.texts();
  await assert.rejects(run("refresh", { style: local }, document(word.context), edit), { values: { reason: "unknown-style", style: local } });
  assert.deepEqual(word.texts(), before);
});

// One accepted citation in a footnote, with the reference after Wind.
async function wind() {
  const word = new Word();
  word.type("Wind");
  await run("insert", { ...NOTES, key: "vale2024" }, document(word.context, planOnce), edit);
  return { word, note: word.main.at(-1), field: citedFields(word)[0] };
}

test("a sentence or picture added during the copy and a failed verification all spare the source", async () => {
  for (const change of ["sentence", "picture", "source", "mark", "sync"]) {
    const { word, note, field } = await wind();
    let copied = false;
    word.context.sync = async () => {
      const target = word.main.find((item) => item instanceof Field);
      if (copied === true && target && change === "sync") {
        copied = "failed";
        throw new Error("Verification failed");
      }
      if (copied || !target) return;
      copied = true;
      if (change === "sentence") note.notes.push(new TextRange(note.notes, "See map 4."));
      if (change === "picture") note.body.inlinePictures.items.push({});
      if (change === "source") field.result.insertText("Different", "Replace");
      if (change === "mark") note.reference.text += target.result.text;
    };
    await assert.rejects(restyle(word, "apa"), change === "sync" ? /Verification failed/ : { word: "actionHalfway" });
    assert.ok(copied && word.main.includes(note) && note.notes.includes(field), change);
    assert.equal(word.main.length, 2, change);
    assert.deepEqual(citedFields(word), [field], change);
  }
});

test("cleanup takes back a wrong result Word delivered only while it is unchanged", async (t) => {
  const papers = [await wind(), await wind()];
  const insert = Result.prototype.insertText;
  t.mock.method(Result.prototype, "insertText", function (text, where) {
    return insert.call(this, "Wrong", where);
  });
  for (const [index, { word, note, field }] of papers.entries()) {
    let copy, space;
    word.context.sync = async () => {
      const target = word.main.find((item) => item instanceof Field);
      if (!target) return;
      if (copy && index) insert.call(target.result, "By hand", "Replace");
      copy = target;
      space = word.main[word.main.indexOf(copy) - 1];
    };
    await assert.rejects(restyle(word, "apa"), { word: index ? "actionCopiesLeft" : "actionHalfway" });
    assert.ok(word.main.includes(note) && note.notes.includes(field));
    assert.equal(word.main.includes(copy), Boolean(index));
    assert.equal(word.main.includes(space), Boolean(index));
    if (index) assert.equal(copy.result.text, "By hand");
  }
});

test("an edit to a copied field survives even when the insertion sync fails", async () => {
  for (const fail of [false, true]) {
    const { word, note, field } = await wind();
    let copy;
    word.context.sync = async () => {
      const target = word.main.find((item) => item instanceof Field);
      if (!target || copy) return;
      copy = target;
      copy.result.insertText("By hand", "Replace");
      if (fail) throw new Error("Word busy");
    };
    await assert.rejects(restyle(word, "apa"), { word: "actionCopiesLeft" });
    assert.ok(word.main.includes(note) && note.notes.includes(field));
    assert.ok(word.main.includes(copy));
    assert.equal(copy.result.text, "By hand");
    assert.equal(word.main[word.main.indexOf(copy) - 1].text, " ");
  }
});

test("cleanup leaves a revised field and its space, and spares a changed or revised space", async () => {
  for (const change of ["field", "deleted", "space", "words", "detached"]) {
    const { word, note } = await wind();
    word.context.document.changeTrackingMode = "TrackMineOnly";
    let copy, space;
    word.context.sync = async () => {
      const target = word.main.find((item) => item instanceof Field);
      if (!target || copy) return;
      copy = target;
      space = word.main[word.main.indexOf(copy) - 1];
      if (change === "field") copy.revised = true;
      if (change === "deleted") copy.deleted = true;
      if (change === "space") space.revised = true;
      if (change === "words") space.text = " more ";
      if (change === "detached") word.main.splice(word.main.indexOf(copy), 0, new TextRange(word.main, "more"));
    };
    const keep = change === "field" || change === "deleted";
    await assert.rejects(restyle(word, "apa"), { word: keep ? "actionCopiesLeft" : "actionHalfway" });
    assert.ok(word.main.includes(note), change);
    assert.ok(word.main.includes(space), change);
    assert.equal(word.main.includes(copy), keep);
    assert.equal(word.context.document.changeTrackingMode, "TrackMineOnly");
  }
});

test("words between the copy and its note mark stop the move and survive cleanup", async () => {
  const { word, note, field } = await wind();
  const words = new TextRange(word.main, "Gale");
  word.context.sync = async () => {
    if (!word.main.includes(words) && word.main.some((item) => item instanceof Field)) {
      word.main.splice(word.main.indexOf(note), 0, words);
    }
  };
  await assert.rejects(restyle(word, "apa"), { word: "actionHalfway" });
  assert.deepEqual(word.main.slice(1), [words, note]);
  assert.deepEqual(citedFields(word), [field]);
});

test("cleanup keeps an edited copy and its note, but removes the other untouched copy", async () => {
  const word = await cited();
  const originals = citedFields(word);
  let changed;
  word.context.sync = async () => {
    const note = word.main.find((item) => item.notes);
    if (!note || changed) return;
    changed = note;
    note.notes[0].result.insertText("By hand", "Replace");
    note.notes.push(new TextRange(note.notes, "See map 4."));
  };
  await assert.rejects(restyle(word, NOTES.style), { word: "actionCopiesLeft" });
  assert.ok(originals.every((field) => word.main.includes(field)));
  assert.deepEqual(word.main.filter((item) => item.notes), [changed]);
  assert.equal(changed.notes[0].result.text, "By hand");
  assert.equal(changed.notes[1].text, "See map 4.");
});

test("cleanup removes only the untouched field if someone adds to its note or reference", async () => {
  for (const change of ["sentence", "reference", "revision", "deleted mark"]) {
    const word = await cited();
    const originals = citedFields(word);
    let changed;
    word.context.sync = async () => {
      const note = word.main.find((item) => item.notes);
      if (!note || changed) return;
      changed = note;
      if (change === "sentence") note.notes.push(new TextRange(note.notes, "See map 4."));
      if (change === "reference") note.reference.text += "Gale";
      if (change === "revision") note.notes.revised = true;
      else if (change === "deleted mark") note.deleted = true;
      else throw new Error("Verification failed");
    };
    await assert.rejects(restyle(word, NOTES.style), { word: "actionHalfway" });
    assert.deepEqual(citedFields(word), originals);
    assert.ok(word.main.includes(changed), change);
    if (change === "sentence") assert.equal(changed.notes[0].text, "See map 4.");
  }
});

test("cleanup warns if a copy cannot be identified or removed", async () => {
  for (const risk of ["changed code", "busy"]) {
    const { word, note, field } = await wind();
    word.context.sync = async () => {
      const copy = word.main.find((item) => item instanceof Field);
      if (!copy) return;
      if (risk === "changed code") copy.code = " ADDIN OTHER ";
      else {
        note.body.inlinePictures.items.push({});
        copy.delete = () => { throw new Error("Word busy"); };
      }
    };
    await assert.rejects(restyle(word, "apa"), { word: "actionCopiesLeft", message: /copies may be left/ });
    assert.ok(word.main.includes(note) && note.notes.includes(field));
    assert.ok(word.main.some((item) => item instanceof Field));
  }
});

test("mixed insertions in either order stay with the person who inserted each citation", async () => {
  for (const first of [false, true]) {
    const { word, note, field } = await wind();
    const fen = Object.assign(new Field(note.notes), { code: field.code.replace(/"citationID":"\w+"/, '"citationID":"another"') });
    fen.result.runs = structuredClone(field.result.runs);
    field.inserted = first;
    fen.inserted = !first;
    note.notes.push(fen);
    await restyle(word, "apa");
    assert.deepEqual(citedFields(word).map((entry) => entry.inserted), [first, !first]);
    assert.ok(word.main.includes(note));
    assert.match(field.result.text, /2024/);
  }
});

test("a late partial or whole insertion with unchanged words stops before moving", async () => {
  for (const whole of [false, true]) {
    const word = await cited();
    const [field] = citedFields(word);
    const late = during("convert", () => {
      if (whole) field.inserted = true;
      else field.partly = { Current: field.result.text, Original: field.result.text.slice(0, -1) };
    });
    await assert.rejects(run("refresh", NOTES, document(word.context), late), { word: "actionDocumentChanged" });
    assert.ok(word.main.includes(field));
  }
});

test("Undo, the wrong note story or an extra note stops formatting halfway", async () => {
  for (const change of ["undo", "endnote", "extra", "number"]) {
    const word = await cited();
    if (change === "number") word.noteAt(word.main.length);
    const before = [...word.main];
    const doc = document(word.context);
    const convert = async (...args) => {
      await doc.convert(...args);
      if (change === "undo") word.main.splice(0, word.main.length, ...before);
      if (change === "extra") word.noteAt(word.main.length);
      if (change === "number") word.main.unshift(word.main.pop());
      if (change === "endnote") {
        const { body } = word.context.document;
        body.endnotes = body.footnotes;
        body.footnotes = { load() {}, items: [] };
      }
    };
    await assert.rejects(run("refresh", NOTES, { ...doc, convert }, edit), { word: "actionHalfway" });
    assert.ok(citedFields(word).every(({ result }) => !result.text.includes("Avery")));
  }
});

test("Track Changes is named if Word refuses or silently ignores restoration", async () => {
  for (const busy of [false, true]) {
    const word = await cited();
    let mode = "TrackMineOnly";
    Object.defineProperty(word.context.document, "changeTrackingMode", {
      get: () => mode, set: (wanted) => { if (wanted === "Off") mode = wanted; },
    });
    word.context.sync = async () => { if (busy && mode === "Off") throw new Error("Word busy"); };
    await assert.rejects(restyle(word, NOTES.style), /Track Changes/);
  }
});

test("a revised space, mark, bookmark or comment keeps a note in place", async () => {
  for (const risk of ["space", "deleted", "inserted", "bookmark", "comment", "revised"]) {
    const { word, note, field } = await wind();
    if (risk === "space") {
      word.caret = word.main.indexOf(note);
      word.type(" ").deleted = true;
    } else note[risk] = true;
    await restyle(word, "apa");
    assert.ok(word.main.includes(note), risk);
    assert.match(field.result.text, /2024/);
  }
});

test("an earlier space or an unsupported story never authorizes a move", async () => {
  for (const risk of ["earlier", "story", "revision"]) {
    const word = await cited();
    const [field] = citedFields(word);
    const gap = word.main[word.main.indexOf(field) - 1];
    const first = word.main[0];
    const before = first.text;
    if (risk === "earlier") gap.earlier = first;
    if (risk === "story") word.storyType = "TextBox";
    if (risk === "revision") gap.revised = true;
    await restyle(word, NOTES.style);
    assert.equal(first.text, before);
    assert.ok(word.main.includes(field), risk);
  }
});

test("adjacent footnotes and an endnote leave in reference order, twice", async () => {
  const word = new Word();
  word.type("Wind");
  for (const key of ["vale2024", "fen2023", "reed2025"]) {
    await run("insert", { ...NOTES, key }, document(word.context, planOnce), edit);
  }
  const { body } = word.context.document;
  const middle = word.main[2];
  body.footnotes = { load() {}, get items() { return word.main.filter((item) => item.notes && item !== middle); } };
  body.endnotes = { load() {}, get items() { return word.main.filter((item) => item === middle); } };
  for (let pass = 0; pass < 2; pass++) {
    if (pass) await restyle(word, NOTES.style);
    await restyle(word, "apa");
    assert.equal(word.texts().join(""), "Wind (Vale, 2024) (Fen, 2023) (Reed, 2025)");
  }
});

test("WordApi 1.5 also keeps a formatting revision and a revised space before a mark", async (t) => {
  const saved = globalThis.Office;
  t.after(() => { globalThis.Office = saved; });
  globalThis.Office = { context: { requirements: { isSetSupported: () => false } } };
  for (const space of [false, true]) {
    const { word, note, field } = await wind();
    if (space) {
      word.caret = word.main.indexOf(note);
      word.type(" ").revised = true;
    } else field.revised = true;
    await restyle(word, "apa");
    assert.ok(word.main.includes(note));
  }
});
