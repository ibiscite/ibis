// SPDX-License-Identifier: MIT
// The real Apps Script source, shared client and Rust fields command.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { setTimeout as pause } from "node:timers/promises";
import { bridged, greeting, table, FakeDoc, mountSidebar } from "./fake.mjs";
import { call, citations, documentStyle, editText, located, run, stepping, survey, returning } from "../word/client.mjs";
import { served } from "../word/served.mjs";
import { citationsSeen, googleDocument, plainCitations } from "./gdocs.mjs";

assert.ok(process.env.IBIS, "Run cargo test --locked -p ibis --test all -- --exact plugins::google_docs");
test("Google's editor can read the script: it refuses ??=, ||= and &&= when it is saved", () => {
  assert.doesNotMatch(readFileSync(new URL("Code.js", import.meta.url), "utf8"), /\?\?=|\|\|=|&&=/);
});
const folder = mkdtempSync(join(tmpdir(), "ibis-google-docs-"));
process.env.IBIS_CONFIG_DIR = join(folder, "config");
mkdirSync(process.env.IBIS_CONFIG_DIR);
writeFileSync(join(process.env.IBIS_CONFIG_DIR, ".ibis-test-profile"), "", { flag: "wx" });
process.env.IBIS_TEST_PROFILE = "1";
const bib = join(folder, "invented.bib");
const binary = process.env.IBIS;
writeFileSync(bib, [
  "@book{vale2024, author={Vale, Avery}, title={Lanterns of the North}, year={2024}, publisher={Imaginary Press}}",
  "@article{fen2023, author={Fen, Rowan}, title={Clouds over invented hills}, journal={Journal of Made-up Weather}, year={2023}, volume={4}, pages={1--9}}",
].join("\n"));
const engine = served(binary, ["--file", bib]);
const editor = await stepping(binary, ["--file", bib]);
const edit = editor.engine;
after(async () => {
  engine.close();
  await editor.close();
  rmSync(folder, { recursive: true, force: true });
});
const ibis = params => engine.call("fields", params);

class Doc extends FakeDoc {
  static async cited(...args) {
    const doc = new Doc(...args);
    await doc.insert();
    return doc;
  }
  async expectNoChangesOnRefresh() {
    assert.equal((await this.command("refresh")).written, 0);
  }
  adapter(ask = engine.call) {
    return googleDocument(async (name, ...args) => {
      if (name === "applyEdits") {
        this.writes++;
        this.beforeWrite?.();
      }
      return bridged(this.context[name](...args.map(v => bridged(v))));
    }, (method, params) => method === "edit" ? edit(params) : ask(method, params));
  }
  command(command, values = {}) {
    return run(command, { style: "apa", defaultStyle: true, ...values }, this.adapter(), edit);
  }
  insert(key = "vale2024", page) { return this.command("insert", { key, page }); }
}

test("a fresh tab can read a copy without properties and cannot commit the source snapshot", async () => {
  const doc = await Doc.cited();
  const original = await citations(doc.adapter());
  const old = doc.context.readDocument();
  doc.id = "another-document";
  assert.equal(doc.context.applyEdits(old, null, old.prefs, [], {}), false);
  doc.tab = "another-tab";
  assert.deepEqual(await citations(doc.adapter()), original);
  delete doc.data.names[Object.keys(doc.data.names).at(-1)];
  await assert.rejects(doc.command("refresh"), /unreadable-field/);
});

test("notes and text restyle through the same refresh and retain the page", async () => {
  const doc = new Doc();
  await doc.command("insert", { key: "vale2024", page: "7", style: "chicago-notes-bibliography" });
  assert.equal((await citations(doc.adapter()))[0].note, 1);
  await doc.expectNoChangesOnRefresh();
  await doc.command("refresh", { style: "apa", defaultStyle: false });
  assert.equal(doc.line.value, "(Vale, 2024, p. 7)");
});

test("a raised number stands right after its word, new or out of a note", async () => {
  const doc = new Doc("Lanterns light the way");
  await doc.command("insert", { key: "vale2024", style: "nature" });
  assert.equal(doc.line.value, "Lanterns light the way1");
  await doc.command("insert", { key: "fen2023" });
  assert.equal(doc.line.value, "Lanterns light the way1 2");
  const noted = new Doc("Lanterns light the way");
  await noted.command("insert", { key: "vale2024", style: "chicago-notes-bibliography" });
  await noted.command("refresh", { style: "nature", defaultStyle: false });
  assert.equal(noted.line.value, "Lanterns light the way1");
});

test("spaces, neighbours and hand-edited wording come through a note style and back", async () => {
  const doc = await Doc.cited("Lanterns light the way");
  await doc.insert("fen2023");
  const text = "Lanterns light the way (Vale, 2024) (Fen, 2023)";
  assert.equal(doc.line.value, text);
  // A person's own words move with their citation, both ways.
  const edited = text.replace("Vale", "Reed");
  doc.data.text = doc.data.text.replace(text, edited);
  const to = (style) => doc.command("refresh", { style, defaultStyle: false });
  await to("chicago-notes-bibliography");
  assert.equal(doc.line.value, "Lanterns light the way\ufffc\ufffc");
  assert.deepEqual((await citations(doc.adapter())).map(c => c.note), [1, 2]);
  assert.ok(Object.values(doc.data.notes).includes(" (Reed, 2024)\n"));
  await doc.expectNoChangesOnRefresh();
  await to("apa");
  assert.equal(doc.line.value, edited);
  assert.deepEqual(doc.data.notes, {});
  // What a person writes in a note keeps it: around the citation, or in its place.
  await to("chicago-notes-bibliography");
  const [first, second] = Object.values(doc.data.marks);
  doc.data.notes[first] = " Reed, as I put it. See also the maps.\n";
  doc.data.notes[second] = doc.data.notes[second].replace("\n", " See also the maps.\n");
  await to("apa");
  assert.equal(doc.line.value, "Lanterns light the way\ufffc\ufffc");
  assert.equal(doc.data.notes[first], " Reed, as I put it. See also the maps.\n");
  assert.equal(doc.data.notes[second], " (Fen, 2023) See also the maps.\n");
});

function oakAndReed() {
  return ["Oak", "Reed"].map((family, i) => {
    const identity = "urn:ibis:" + String(i).repeat(64);
    const item_data = JSON.stringify({ id: identity, type: "book", title: "Invented " + family,
      author: [{ family }], issued: { "date-parts": [[2020]] } });
    return { identity, item_data };
  });
}

test("three Ibis Undos return a Chicago note and a pair to the original words", async () => {
  const doc = await Doc.cited("Atlas");
  const read = async () => {
    const { prefs, fields } = await doc.adapter().read();
    return { prefs, fields, text: doc.data.text, notes: doc.data.notes };
  };
  const one = await read();
  const resolvedReferences = oakAndReed();
  const inserted = await doc.command("insert", { resolvedReferences });
  assert.equal(inserted.claims[0].is, "done");
  const two = await read();
  assert.match(two.text, /Oak, 2020; Reed, 2020/);
  await doc.command("refresh", { style: "ieee", defaultStyle: false });
  const three = await read();
  await doc.command("refresh", { style: "chicago-notes-bibliography", defaultStyle: false });
  assert.equal(Object.keys(doc.data.marks).length, 2);
  for (const expected of [three, two, one]) {
    const result = await doc.command("undo");
    assert.equal(result.claims[0].is, "taken-back", result.warning);
    assert.deepEqual(await read(), expected);
  }
});

test("Undo removes a new footnote with its mark only while it holds just that citation", async () => {
  for (const own of ["", "My note."]) {
    const doc = new Doc("Atlas");
    await doc.command("insert", { key: "vale2024", style: "chicago-notes-bibliography" });
    const [note] = Object.keys(doc.data.notes);
    if (own) doc.edit(1, 1, own, note);
    await doc.command("undo");
    assert.equal(doc.line.value, own ? "Atlas\ufffc" : "Atlas");
    assert.deepEqual(Object.values(doc.data.notes).map(text => text.trim()), own ? [own] : []);
  }
});

test("Undo restores the italic words of a Chicago note", async () => {
  const doc = new Doc("Atlas");
  const identity = "urn:ibis:" + "c".repeat(64);
  const item_data = JSON.stringify({ id: identity, type: "book", title: "Glass Tides",
    author: [{ family: "Dune", given: "Mina" }], issued: { "date-parts": [[2020]] } });
  await doc.command("insert", { resolvedReferences: [{ identity, item_data }], style: "chicago-notes-bibliography" });
  const italic = () => {
    const [[id, text]] = Object.entries(doc.data.notes);
    return [...text].filter((_, at) => doc.data.styles[id]?.[at]?.italic).join("");
  };
  assert.equal(italic(), "Glass Tides");
  await doc.command("refresh", { style: "american-medical-association", defaultStyle: false });
  await doc.command("undo");
  assert.equal(italic(), "Glass Tides");
  doc.at = 1;
  await doc.command("insert", { resolvedReferences: [{ identity, item_data }] });
  const result = await doc.command("undo");
  assert.equal(result.claims.length, 1, result.warning);
  assert.doesNotMatch(result.warning, /\.\.|\.,/);
  assert.equal(italic(), "Glass Tides");
});

test("a citation typed over before Undo does not cost the bibliography its italics", async () => {
  const doc = new Doc("Atlas");
  for (const [letter, title] of [["c", "Glass Tides"], ["d", "Lantern Bay"]]) {
    const identity = "urn:ibis:" + letter.repeat(64);
    const item_data = JSON.stringify({ id: identity, type: "book", title,
      author: [{ family: "Dune", given: "Mina" }], issued: { "date-parts": [[2020]] } });
    await doc.command("insert", { resolvedReferences: [{ identity, item_data }], style: "ieee" });
  }
  await doc.command("bibliography");
  const italic = () => [...doc.data.text].filter((_, at) => doc.data.styles[""]?.[at]?.italic).join("");
  const titles = italic();
  assert.match(titles, /Glass Tides/);
  assert.match(titles, /Lantern Bay/);
  await doc.command("refresh", { style: "american-medical-association", defaultStyle: false });
  const first = doc.data.text.indexOf("1");
  assert.ok(first > 0, doc.data.text);
  doc.edit(first, first + 1, "mine");
  await doc.command("undo");
  assert.match(doc.data.text, /mine/);
  assert.equal(italic(), titles);
});

test("Ibis Undo removes the bibliography with its own heading and spacing", async () => {
  const doc = await Doc.cited("Atlas");
  const before = doc.data.text;
  await doc.command("bibliography");
  const result = await doc.command("undo");
  assert.equal(doc.data.text, before, JSON.stringify(result));
  assert.equal((await doc.adapter().read()).fields.length, 1);
});

test("Undo of a style change names what it took back in a person's words", async () => {
  const doc = await Doc.cited("Atlas");
  await doc.command("bibliography");
  await doc.command("refresh", { style: "ieee", defaultStyle: false });
  const { warning } = await doc.command("undo");
  assert.match(warning, /the bibliography/);
  assert.match(warning, /the document’s citation settings/);
  assert.doesNotMatch(warning, /preferences/);
});

test("Undo leaves a heading the author rewrote", async () => {
  const doc = await Doc.cited("Atlas");
  await doc.command("bibliography");
  doc.data.text = doc.data.text.replace("References", "More books");
  await doc.command("undo");
  assert.match(doc.data.text, /More books/);
  assert.equal((await doc.adapter().read()).fields.length, 1);
});

test("the shared placement steps, bibliography formatting and metadata undo together", async () => {
  const doc = await Doc.cited("📚");
  const before = await doc.adapter().read();
  await doc.command("bibliography");
  const batch = doc.batches.at(-1);
  assert.ok(batch.some(r => r.updateParagraphStyle?.paragraphStyle.namedStyleType === "HEADING_1"));
  assert.ok(batch.some(r => r.updateParagraphStyle?.paragraphStyle.indentStart.magnitude === 36));
  assert.ok(batch.some(r => r.updateTextStyle?.textStyle.italic));
  await doc.expectNoChangesOnRefresh();
  doc.undo();
  assert.deepEqual(await doc.adapter().read(), before);
});

test("another tab and a rejected batch leave surrounding Unicode and ranges alone", async () => {
  const doc = new Doc("📚 Atlas", 2);
  doc.beforeWrite = () => doc.tab += "x";
  await assert.rejects(doc.insert(), /changed/);
  doc.beforeWrite = null;
  doc.reject = "createNamedRange";
  await assert.rejects(doc.insert(), /denied/);
  assert.equal(doc.line.value, "📚 Atlas");
  assert.equal(doc.history.length, 0);
  assert.deepEqual(doc.data.names, {});
});

test("a rejected footnote fill removes only the staged blank mark", async () => {
  const doc = new Doc("📚");
  doc.reject = "createNamedRange";
  await assert.rejects(doc.command("insert", { key: "vale2024", style: "chicago-notes-bibliography" }), /denied/);
  assert.equal(doc.line.value, "📚");
  assert.deepEqual(doc.data.notes, {});
});

test("a restyle cut off at any stage is either as before or completely changed", async () => {
  const cited = async () => {
    const doc = await Doc.cited("Lanterns light the way");
    await doc.insert("fen2023");
    return doc;
  };
  const notes = { style: "chicago-notes-bibliography", defaultStyle: false };
  const complete = await cited();
  await complete.command("refresh", notes);
  const said = doc => [doc.line.value, Object.values(doc.data.notes)];
  // `before` a batch is taken, after somebody typed there, or once it is `taken`
  // but the reply is lost; at every batch until the change needs no more.
  for (const at of ["before", "typed", "taken"]) {
    for (let stage = 1; ; stage++) {
      assert.ok(stage < 50, "the restyle never finished");
      const doc = await cited();
      const before = structuredClone(doc.data);
      let batches = 0;
      doc.batch = (...args) => {
        const now = ++batches === stage;
        if (now && at === "typed") {
          doc.data.text = doc.data.text.replace("Lanterns", "Lampions");
          doc.revision++;
        }
        if (now && at !== "taken") throw Error("Docs refused");
        const reply = FakeDoc.prototype.batch.apply(doc, args);
        if (now) throw Error("Docs refused");
        return reply;
      };
      const error = await doc.command("refresh", notes).then(() => null, error => error);
      if (at === "taken" && error?.message === "blankNotes") {
        // Only the lost reply could prove that the blank notes are Ibis's.
        assert.equal(doc.data.text.replaceAll("\ufffc", ""), before.text);
        assert.ok(Object.values(doc.data.notes).every(text => text === " \n"));
        continue;
      }
      if (!error) {
        assert.deepEqual(said(doc), said(complete), `${at} at ${stage}`);
        if (batches < stage) break;
        continue;
      }
      assert.match(error.message, /Docs refused/);
      if (at === "typed") before.text = before.text.replace("Lanterns", "Lampions");
      assert.equal(doc.data.text, before.text, `${at} at ${stage}`);
      assert.deepEqual(doc.data.notes, {});
      assert.deepEqual(doc.data.names, before.names);
    }
  }
});

test("a blank note somebody else just made stays when a restyle fails, wherever it is", async () => {
  for (const place of [() => 3, body => body.requests[0].createFootnote.location.index]) {
    const doc = await Doc.cited("Lanterns light the way");
    doc.batch = (body, id) => {
      const location = { tabId: doc.tab, index: place(body) };
      const theirs = { writeControl: { requiredRevisionId: String(doc.revision) }, requests: [{ createFootnote: { location } }] };
      FakeDoc.prototype.batch.call(doc, theirs, id);
      throw Error("Docs refused");
    };
    await assert.rejects(doc.command("refresh", { style: "chicago-notes-bibliography", defaultStyle: false }), /blankNotes/);
    assert.equal(Object.keys(doc.data.notes).length, 1);
  }
});

test("an empty note left behind is named, and the picked citation can still go in", async () => {
  const doc = new Doc("Lanterns light the way");
  const { elements, words } = await openedSidebar(doc, picks());
  elements.style.value = "chicago-notes-bibliography";
  await elements.style.onchange();
  assert.equal(documentStyle(await doc.adapter().read()), "chicago-notes-bibliography");
  doc.batch = (...args) => { FakeDoc.prototype.batch.apply(doc, args); throw Error("disconnected"); };
  await elements.cite.onclick();
  assert.equal(elements.status.textContent, words.blankNotes);
  assert.equal(elements.again.hidden, false);
});

test("a restyle that loses Ibis makes at most one complete change", async () => {
  for (let answers = 0; ; answers++) {
    assert.ok(answers < 50, "the restyle never finished");
    const doc = await Doc.cited("Lanterns light the way");
    doc.batches.length = 0;
    let left = answers;
    const dying = message => left-- > 0 ? edit(message) : Promise.reject(Error("Ibis is gone"));
    const values = { style: "chicago-notes-bibliography" };
    const error = await run("refresh", values, doc.adapter(), dying).then(() => null, error => error);
    if (!error) {
      assert.ok(answers > 1 && doc.batches.length);
      return;
    }
    assert.match(error.message, /Ibis is gone/);
    // Ibis can disappear on the extra turn that reads the completed write.
    if (doc.batches.length) {
      assert.equal(doc.batches.length, 2);
      const [citation] = await citations(doc.adapter());
      assert.ok(citation.note);
    }
  }
});

test("numbering includes unrelated notes and insertion before an existing reference", async () => {
  const doc = new Doc("A. B.");
  doc.data.marks[2] = "other";
  doc.data.notes.other = " Leave me alone.\n";
  await doc.command("insert", { key: "vale2024", style: "chicago-notes-bibliography" });
  doc.offset = 2;
  await doc.insert("fen2023");
  assert.deepEqual((await citations(doc.adapter())).map(c => c.note), [2, 3]);
  assert.equal(doc.data.notes.other, " Leave me alone.\n");
  await doc.expectNoChangesOnRefresh();
});

for (const name of ["ibis-apa", "notes"]) {
  test(name + " Word fields survive a Docs copy, restyle, Undo, locator edit and return", async () => {
    const file = new URL("../../fixtures/zotero/word/" + name + ".json", import.meta.url);
    const original = JSON.parse(readFileSync(file, "utf8"));
    original.name = "Invented.docx";
    const doc = new Doc(original.fields.map(f => f.note ? "\ufffc" : f.text.replaceAll("\r", "\n")).join("\n"));
    for (const f of original.fields.filter(f => f.note)) {
      doc.data.marks[doc.data.text.indexOf("\ufffc", 1 + Object.keys(doc.data.marks).length * 2)] = f.id;
      doc.data.notes[f.id] = " " + f.text + "\n";
    }
    const mismatch = structuredClone(original);
    mismatch.fields[0].text += "!";
    await assert.rejects(doc.adapter().importWord(mismatch), /missing/);
    assert.equal(doc.batches.length, 0);
    await doc.adapter().importWord(original);
    doc.id = "copied";
    const before = await doc.adapter().read();
    await doc.expectNoChangesOnRefresh();
    const style = name === "notes" ? "apa" : "chicago-notes-bibliography";
    await doc.command("refresh", { style, defaultStyle: false });
    assert.equal(documentStyle(await doc.adapter().read()), style);
    await doc.expectNoChangesOnRefresh();
    doc.undo();
    if (name !== "notes") doc.undo(); // The separate blank-reference batch.
    assert.deepEqual(await doc.adapter().read(), before);
    const [, second] = await citations(doc.adapter());
    await doc.command("revise", { original: second, field: second.id, references: located(second, [{ term: "page", value: "41" }]) });
    const returned = await doc.adapter().read();
    let result;
    const word = {
      read: () => !result ? original : { ...original, prefs: result.prefs, fields: original.fields.map(field => {
        const edit = result.edits.find(edit => edit.id === field.id);
        return { ...field, text: edit.code_only ? field.text : editText(edit), code: edit.code };
      }) },
      apply: (_, answer) => { result = answer; },
    };
    await run("transfer", await returning(original, returned), word, edit);
    assert.ok(result.edits[1].text.includes("41"));
    assert.ok(result.edits.at(-1).code.startsWith(" ADDIN ZOTERO_BIBL "));
    assert.deepEqual(result.edits.map(e => e.expect), original.fields.map(f => f.code));
    result = null;
    original.fields[0].text += "!";
    await assert.rejects(returning(original, returned), /changed/);
  });
}

test("inserting inside a linked, styled run clears formatting only inside the insertion", async () => {
  const doc = await Doc.cited("Weather shifted.", 7);
  assert.equal(doc.line.value, "Weather (Vale, 2024) shifted.");
  const styles = doc.batches[0].filter(r => r.updateTextStyle).map(r => r.updateTextStyle);
  assert.equal(styles[0].range.startIndex, 8);
  assert.equal(styles.at(-1).range.endIndex, 8 + " (Vale, 2024)".length);
  assert.ok(styles.every(s => s.fields.includes("link") && !s.textStyle.link && !s.textStyle.bold));
});

test("paragraph and child offsets survive split text, a page edit and a fresh read", async () => {
  const doc = new Doc("📚 Notes end.");
  const prefix = "📚 Notes";
  doc.getCursor = () => {
    const p = { getType: () => 2, getParent: () => ({ getType: () => 3, getChildIndex: () => 0 }),
      getChild: () => ({ getType: () => 1, asText: () => ({ getText: () => prefix }) }) };
    return { getElement: () => p, getOffset: () => 1 };
  };
  await doc.insert();
  assert.equal(doc.line.value, "📚 Notes (Vale, 2024) end.");
  const [original] = await citations(doc.adapter());
  delete doc.getCursor;
  doc.offset = doc.line.value.indexOf("2024") + 2;
  await assert.rejects(doc.insert(), /caret/);
  doc.offset = 0;
  await doc.command("revise", { original, field: original.id, references: located(original, [{ term: "page", value: "9" }]) });
  assert.equal(doc.line.value, "📚 Notes (Vale, 2024, p. 9) end.");
  assert.ok(doc.batches.at(-1).every(r => !r.updateTextStyle ||
    r.updateTextStyle.range.endIndex <= doc.line.value.indexOf(" end.") + 1));
  assert.equal((await citations(doc.adapter()))[0].text, "(Vale, 2024, p. 9)");
  assert.equal(doc.writes, 2);
});

test("two citations, zero edits on refresh, then a page edit keeps the other range intact", async () => {
  const doc = new Doc();
  await doc.insert("vale2024", "7");
  await doc.insert("fen2023");
  assert.equal(doc.line.value, "(Vale, 2024, p. 7) (Fen, 2023)");
  assert.deepEqual(await doc.command("refresh"), { written: 0, kept: [] });
  assert.equal(doc.writes, 2);
  const [original] = await citations(doc.adapter());
  await doc.command("revise", { original, field: original.id, references: located(original, [{ term: "page", value: "41" }]) });
  assert.equal(doc.line.value, "(Vale, 2024, p. 41) (Fen, 2023)");
  assert.equal(doc.writes, 3);
  const [first, second] = await citations(doc.adapter());
  assert.equal(first.id, original.id);
  assert.equal(first.items[0].locator, "41");
  assert.equal(second.text, "(Fen, 2023)");
});

test("a CSL sub verbo locator reopens with its picker term", async () => {
  const doc = await Doc.cited();
  const [first] = await citations(doc.adapter());
  await doc.command("revise", { original: first, field: first.id, references: located(first, [{ term: "sub-verbo", value: "fog" }]) });
  const [original] = await citations(doc.adapter());
  assert.equal(original.items[0].label, "sub-verbo");
});

test("bibliography uses one range under its heading with italics and hanging indents", async () => {
  const doc = await Doc.cited();
  await doc.insert("fen2023");
  await doc.command("bibliography");
  assert.equal(doc.writes, 3);
  const [, blank, heading, ...entries] = doc.data.text.trimEnd().split("\n");
  assert.equal(blank, "");
  assert.equal(heading, "References");
  assert.equal(entries.length, 2);
  const batch = doc.batches.at(-1);
  const styles = batch.filter(r => r.updateParagraphStyle).map(r => r.updateParagraphStyle.paragraphStyle);
  assert.ok(styles.some(s => s.namedStyleType === "HEADING_1"));
  assert.ok(styles.some(s => s.indentStart.magnitude === 36 && s.indentFirstLine.magnitude === 0));
  assert.ok(batch.some(r => r.updateTextStyle?.textStyle.italic &&
    doc.data.text.slice(r.updateTextStyle.range.startIndex, r.updateTextStyle.range.endIndex).includes("Lanterns")));
  assert.equal((await survey(doc.adapter())).bibliography, "bibl");
  await doc.expectNoChangesOnRefresh();
  await assert.rejects(doc.command("bibliography"), /bibl/);
  assert.equal(doc.writes, 3);
});

test("APA to Chicago author-date rewrites two citations and the list in one write call", async () => {
  const doc = await Doc.cited();
  await doc.insert("fen2023");
  await doc.command("bibliography");
  const result = await doc.command("refresh", { style: "chicago-author-date", defaultStyle: false });
  assert.equal(result.written, 3);
  assert.equal(doc.writes, 4);
  assert.equal(doc.line.value, "(Vale 2024) (Fen 2023)");
  assert.equal(documentStyle(await doc.adapter().read()), "chicago-author-date");
  assert.equal(doc.data.text.trimEnd().split("\n").length, 5);
  await doc.expectNoChangesOnRefresh();
  assert.equal(doc.writes, 4);
});

test("Keep preserves the hand-edited named range and Restore replaces only that range", async () => {
  const doc = await Doc.cited();
  const [first] = await citations(doc.adapter());
  doc.data.text = doc.data.text.replace("Vale", "Reed");
  const result = await doc.command("refresh");
  assert.deepEqual(result.kept, [{ id: first.id, reason: "edited" }]);
  assert.equal(doc.line.value, "(Reed, 2024)");
  assert.equal(doc.writes, 1);
  const range = doc.context.readDocument().fields[0].from;
  const [manual] = await citations(doc.adapter());
  await doc.command("keep", { field: first.id, original: manual });
  assert.equal(doc.context.readDocument().fields[0].from, range);
  assert.equal(doc.line.value, "(Reed, 2024)");
  await assert.rejects(doc.command("restore", { field: first.id, original: manual }), { word: "actionCitationChanged" });
  const [kept] = await citations(doc.adapter());
  await doc.command("restore", { field: first.id, original: kept });
  assert.equal(doc.line.value, "(Vale, 2024)");
});

test("deleting a citation clears the bibliography without touching unrelated ranges", async () => {
  const doc = await Doc.cited();
  await doc.command("bibliography");
  const [item] = await citations(doc.adapter());
  const length = doc.line.value.length;
  doc.data.text = " " + doc.data.text.slice(length + 1);
  for (const [key, named] of Object.entries(doc.data.names)) {
    if (named.name.startsWith("ibis_" + item.id)) delete doc.data.names[key];
    else {
      named.ranges[0].startIndex -= length;
      named.ranges[0].endIndex -= length;
    }
  }
  doc.data.names.foreign = { name: "other" };
  await doc.command("refresh");
  assert.equal(doc.context.readDocument().fields.length, 0);
  assert.equal(doc.data.names.foreign.name, "other");
  assert.ok(!doc.data.text.includes("Lanterns"));
  assert.ok(doc.batches.flat().every(r => !r.deleteNamedRange ||
    r.deleteNamedRange.tabsCriteria.tabIds[0] === doc.tab));
});

test("missing metadata and a changed document stop the write without replacing text", async () => {
  const doc = new Doc("Map");
  doc.beforeWrite = () => { doc.data.text = " Atlas\n"; doc.revision++; };
  let started = false;
  await assert.rejects(run("insert", { key: "vale2024", style: "apa" }, doc.adapter(), edit, () => {
    started = true;
    return () => { started = false; };
  }), /changed/);
  assert.equal(started, false);
  assert.equal(doc.line.value, "Atlas");
  assert.deepEqual(doc.data.names, {});
  doc.beforeWrite = null;
  doc.offset = 5;
  await doc.insert();
  const intact = structuredClone(doc.data.names);
  for (const key of [Object.keys(intact)[0], Object.keys(intact).at(-1)]) {
    doc.data.names = structuredClone(intact);
    delete doc.data.names[key];
    await assert.rejects(doc.command("refresh"), /unreadable-field/);
  }
  assert.equal(doc.writes, 2);
});

test("a virtual placeholder spends no write permission until Apps Script is called", async () => {
  const doc = new Doc();
  const events = [];
  doc.beforeWrite = () => events.push("apply");
  const insert = key => run("insert", { key, style: "apa" }, doc.adapter(), edit, () => { events.push("begin"); });
  await assert.rejects(insert("missing"));
  assert.deepEqual(events, []);
  await insert("vale2024");
  assert.deepEqual(events, ["begin", "apply"]);
});

test("Unicode range pieces reassemble and overflow is refused before any text changes", () => {
  const doc = new Doc("x");
  const code = "🌤".repeat(5500);
  const field = { id: "large", code, from: 1, to: 2 };
  const requests = [];
  doc.context.anchor_(requests, { tabId: doc.tab }, field, "prefs", null);
  assert.ok(requests.length > 1);
  doc.batch({ requests, writeControl: { requiredRevisionId: "1" } }, doc.id);
  assert.equal(doc.context.readDocument().fields[0].code, code);
  assert.throws(() => doc.context.anchor_([], { tabId: doc.tab }, { ...field, id: "x".repeat(256) }, "prefs", null), /storage/);
  assert.equal(doc.line.value, "x");
});

test("a lost Docs reply is uncertain only once the host write starts", async () => {
  const doc = new Doc();
  let began = false;
  await assert.rejects(run("insert", { style: "apa", key: "absent" }, doc.adapter(), edit,
    () => { began = true; }));
  assert.equal(began, false);
  const before = [];
  const adapter = googleDocument(async name => {
    before.push(name);
    if (name === "applyEdits") throw Error("lost reply");
    return structuredClone(doc.context[name]());
  }, async () => ({ steps: [{ step: "insert-field" }] }));
  await assert.rejects(run("insert", { style: "apa", key: "vale2024" }, adapter, edit,
    () => before.push("begin")), /lost reply/);
  assert.deepEqual(before, ["readDocument", "begin", "applyEdits", "readDocument"]);
});

test("a lost reply after a Docs commit leaves one citation and never offers it again", async () => {
  const doc = new Doc();
  const { elements, words } = await openedSidebar(doc, picks());
  doc.loseReply = true;
  await elements.cite.onclick();
  assert.equal(doc.line.value, "(Vale, 2024)");
  assert.match(elements.status.textContent, /Check your document/);
  assert.equal(elements.again.hidden, true);
  assert.notEqual(elements.status.textContent, words.unavailable);
});

test("a picked citation waits for a better place, and a cancelled one leaves nothing", async () => {
  const doc = new Doc();
  const asked = [];
  const { elements, words } = await openedSidebar(doc, picks(() => asked.push("picked")));
  const { offset } = doc;
  doc.offset = null;
  await elements.cite.onclick();
  assert.equal(elements.status.textContent, words.caret);
  assert.equal(elements.again.hidden, false);
  doc.offset = offset;
  await elements.again.onclick();
  assert.equal(doc.line.value, "(Vale, 2024)", elements.status.textContent);
  assert.equal(elements.again.hidden, true);
  assert.deepEqual(asked, ["picked"], "picked once");

  const other = new Doc(), pane = await openedSidebar(other, picks(() => pane.elements.cancel.onclick()));
  await pane.elements.cite.onclick();
  assert.equal(other.line.value, "");
  assert.equal(pane.elements.status.textContent, "");
  assert.equal(pane.elements.cancel.hidden, true);
});

test("the citation goes where the cursor was at Cite, and waits when that place is gone", async () => {
  const doc = new Doc("First. Second.", 5);
  let meanwhile = () => { doc.offset = 13; };
  const { elements, words } = await openedSidebar(doc, picks(() => meanwhile()));
  await elements.cite.onclick();
  assert.equal(doc.line.value, "First (Vale, 2024). Second.", elements.status.textContent);

  // Somebody typed too, so nobody knows where the first place is now.
  doc.offset = 5;
  meanwhile = () => { doc.edit(1, 1, "The "); doc.offset = 30; };
  const text = "The " + doc.line.value;
  await elements.cite.onclick();
  assert.equal(doc.line.value, text);
  assert.equal(elements.again.hidden, false);
  assert.notEqual(elements.status.textContent, words.unavailable);
  await elements.again.onclick();
  assert.equal(doc.line.value, text.replace("Second.", "Second (Vale, 2024)."), elements.status.textContent);
});

test("a cursor inside a citation says so, and the pick waits", async () => {
  const doc = await Doc.cited("First. Second.", 5);
  doc.offset = doc.line.value.indexOf("Vale") + 2;
  const text = doc.line.value;
  const { elements, words } = await openedSidebar(doc, picks());
  await elements.cite.onclick();
  assert.equal(doc.line.value, text);
  assert.equal(elements.status.textContent, words.caret);
  assert.equal(elements.again.hidden, false);
});

test("a picked citation can be retried only in the tab it was picked for", async () => {
  const doc = new Doc("First.", 5);
  const { elements, words } = await openedSidebar(doc, picks());
  const { tab, offset } = doc;
  doc.offset = null;
  await elements.cite.onclick();
  assert.equal(elements.again.hidden, false);

  doc.tab = "copy-of-first";
  doc.offset = offset;
  await elements.again.onclick();
  assert.equal(doc.line.value, "First.");
  assert.equal(elements.status.textContent, words.actionDocumentChanged);
  assert.equal(elements.again.hidden, false);

  doc.tab = tab;
  await elements.again.onclick();
  assert.equal(doc.line.value, "First (Vale, 2024).");
  assert.equal(elements.again.hidden, true);
});

test("a pick stays when Google refuses the change, and goes when nobody knows", async () => {
  const doc = new Doc("First.", 5);
  const { elements, words } = await openedSidebar(doc, picks());
  doc.reject = "createNamedRange";
  await elements.cite.onclick();
  assert.equal(elements.status.textContent, words.unwritten);
  assert.equal(elements.again.hidden, false);
  doc.reject = null;
  await elements.again.onclick();
  assert.equal(doc.line.value, "First (Vale, 2024).");
});

test("the paper of a citation can be chosen again, and the page stays with the same one", async () => {
  const doc = new Doc("First.", 5);
  await doc.insert("fen2023", "7");
  const { elements } = await openedSidebar(doc, picks());
  const choose = () => pageRow(elements).children[1].onclick();
  await choose();
  assert.equal(doc.line.value, "First (Vale, 2024).", elements.status.textContent);
  const [first] = await citations(doc.adapter());
  await doc.command("revise", { original: first, field: first.id, references: located(first, [{ term: "page", value: "3" }]) });
  await elements.refresh.onclick();
  await choose();
  assert.equal(doc.line.value, "First (Vale, 2024, p. 3).", elements.status.textContent);
  assert.equal((await citations(doc.adapter())).length, 1);
});

test("a citation never goes into the next paragraph that begins alike", async () => {
  const doc = new Doc("Study A.\nStudy B.", 5);
  doc.beforeWrite = () => doc.edit(1, 10);
  await assert.rejects(doc.insert(), /changed/);
  assert.equal(doc.line.value, "Study B.");
});

test("Cancel holds a pick that comes back at the same moment", async () => {
  const doc = new Doc("First.", 5);
  const { elements } = await openedSidebar(doc, picks(() => elements.cancel.onclick()));
  await elements.cite.onclick();
  assert.equal(doc.line.value, "First.");
  assert.equal(elements.again.hidden, true);
  assert.equal(elements.status.textContent, "");
});

test("what is chosen in one tab never changes another, even its copy", async () => {
  const doc = await Doc.cited("Maps", 4);
  const { elements } = await openedSidebar(doc);
  const here = doc.tab, before = structuredClone(doc.data);
  await elements.unlink.onclick();
  const [page] = pageRow(elements).children;
  const save = citationBody(elements).children.at(-1);
  page.value = "7";
  doc.tab = "another";
  await save.onclick();
  await elements["unlink-ask"].children[1].onclick();
  assert.deepEqual(doc.data, before);
  doc.tab = here;
  await elements.unlink.onclick();
  await elements["unlink-ask"].children[1].onclick();
  assert.deepEqual(doc.data.names, {});
});

test("the packaged sidebar forgets expired permission and reconnects only on request", async () => {
  const { dir, html } = sidebar();
  assert.deepEqual(readdirSync(dir).sort(), ["Code.gs", "appsscript.json", "sidebar.html"]);
  const js = html.split('<script type="module">')[1].split("</script>")[0];
  for (const value of ["function run(", "function googleDocument(", "Cite your papers here"]) assert.ok(js.includes(value));
  const doc = new FakeDoc("", 0, readFileSync(join(dir, "Code.gs"), "utf8"));
  const events = [], requests = [];
  let expired = false, pass;
  const kept = new Map();
  const { elements, main, document } = await mountSidebar(html, doc, events, (url, options) => {
    const { method, params } = JSON.parse(options.body);
    requests.push(method ?? url.split("/").at(-1));
    assert.ok(!JSON.stringify(options).includes("invented"), "the key stays in the browser");
    const ok = data => Response.json({ ok: true, data });
    if (url.endsWith("/pair")) return ok({ token: "invented" });
    if (expired) return Response.json({ ok: false, error: "token" }, { status: 401 });
    if (url.endsWith("/hello")) {
      const answer = greeting(JSON.parse(options.body));
      pass = answer.pass;
      return ok(answer);
    }
    assert.equal(options.headers.Authorization, "Bearer " + pass);
    if (method === "styles") return ok({ styles: [{ id: "apa", title: "APA" }] });
    if (method === "disconnect") return ok(null);
    throw Error(method);
  }, kept, () => ({error:expired ? "connect" : "closed"}));
  const { connect, cite, disconnect } = elements;
  assert.deepEqual(events, []);
  await connect.onclick();
  assert.equal(main.hidden, false, elements.status.textContent);
  assert.equal(document.activeElement, cite);
  assert.deepEqual(events, ["readDocument"]);
  assert.equal(doc.context.pairingToken, undefined);
  assert.equal(doc.context.savePairing, undefined);
  assert.deepEqual(doc.data.names, {});
  await cite.onclick();
  assert.match(elements.status.textContent, /Open Ibis/);
  assert.equal(main.hidden, false);
  kept.set("ibis-cited", "[]");
  expired = true;
  await cite.onclick();
  assert.equal(main.hidden, true);
  assert.ok(!kept.has("ibis-cited"), "what it cited is gone once Ibis disconnected");
  assert.equal(document.activeElement, connect);
  assert.equal(requests.filter(method => method === "pair").length, 1);
  expired = false;
  await connect.onclick();
  await disconnect.onclick();
  assert.equal(requests.at(-1), "disconnect");
  assert.equal(main.hidden, true);
});

// The packaged sidebar over an invented Doc. The engine answers fields,
// placement and styles; only the pick and the pairing are played here.
const citationBody = ({ citations }) => citations.children[0].children[1];
const pageRow = elements => citationBody(elements).children.find(el => el.className === "page");
let built;
function sidebar() {
  if (built) return built;
  const dir = mkdtempSync(join(folder, "sidebar-"));
  execFileSync(binary, ["gdocs", "files", dir, "--language", "en-US"]);
  const html = readFileSync(join(dir, "sidebar.html"), "utf8");
  return built = { dir, html, words: JSON.parse(/^const catalogue = (.*);$/m.exec(html)[1]).words };
}
// Ibis's own picker, where the person takes a moment and then picks one paper.
const picks = (seen = () => {}) => ({choose() {
  seen();
  return {citation: { style: "apa", references: [{
    identity: "urn:ibis:document:item-vale", item_data: JSON.stringify({ id: "urn:ibis:document:item-vale", type: "book",
      title: "Lanterns of the North", author: [{ family: "Vale", given: "Avery" }], issued: { "date-parts": [[2024]] } }),
  }] } };
}});
async function openedSidebar(doc, answer = () => undefined, kept = new Map()) {
  const { html, words } = sidebar();
  const known = kept.has("ibis-connection");
  const pane = await mountSidebar(html, doc, [], async (url, options) => {
    const { method, params } = JSON.parse(options.body);
    const ok = data => Response.json({ ok: true, data });
    if (url.endsWith("/hello")) return ok(greeting(JSON.parse(options.body), kept.get("ibis-connection")));
    const own = !answer.choose && answer(method, params, ok);
    if (own) return own;
    if (url.endsWith("/pair")) return ok({ token: "invented" });
    if (method === "field-review") return ok({ prefs: params.prefs, fields: params.fields.map(() => ({ issues: [], actions: [] })) });
    if (method === "edit") return ok(await edit(params));
    return ok(await call(binary, ["--file", bib], method, params));
  }, kept, answer.choose);
  // It connects by itself where it did before.
  if (known) for (let i = 0; i < 400 && pane.document.body["aria-busy"]; i++) await pause(25);
  else await pane.elements.connect.onclick();
  return { ...pane, words };
}

test("a co-author typing while citations move into notes leaves no empty notes behind", async () => {
  const doc = await Doc.cited();
  await doc.insert("fen2023");
  const text = doc.line.value;
  const batch = doc.batch;
  doc.batch = function (body, id) {
    // Another person types at the end between the two batches.
    if (doc.batches.at(-1)?.[0].createFootnote && !body.requests[0].createFootnote && !doc.typed) {
      doc.typed = true;
      doc.data.text = doc.data.text.replace(/\n$/, " More.\n");
      doc.revision++;
    }
    return batch.call(this, body, id);
  };
  await doc.command("refresh", { style: "chicago-notes-bibliography", defaultStyle: false }).catch(() => {});
  assert.ok(!Object.values(doc.data.notes).includes(" \n"),
    `the paper read ${JSON.stringify(text)} and now has ${Object.values(doc.data.notes).filter(n => n === " \n").length} empty notes: ${JSON.stringify(doc.data.text)}`);
});

test("a new revision alone interrupts neither insertion nor Undo", async () => {
  const doc = new Doc("Atlas");
  const original = doc.data.text;
  doc.beforeWrite = () => { doc.revision++; };
  doc.advance = () => {};
  await doc.insert();
  assert.equal(doc.line.value, "Atlas (Vale, 2024)");
  doc.advance = () => {};
  await doc.command("undo");
  assert.equal(doc.data.text, original);
  assert.equal(doc.batches.length, 2);
  doc.advance = data => { data.text = data.text.replace("Atlas", "Marsh"); };
  await assert.rejects(doc.insert());
  assert.equal(doc.line.value, "Marsh");
  assert.equal(doc.batches.length, 2);
});

test("a co-author typing elsewhere does not refuse a citation", async () => {
  const doc = new Doc("First. Second.", 5);
  doc.beforeWrite = () => { doc.data.text = doc.data.text.replace(/\n$/, " Third.\n"); doc.revision++; };
  await doc.insert();
  assert.equal(doc.line.value, "First (Vale, 2024). Second. Third.");
});

test("a citation cannot move to the surviving copy of a repeated paragraph", async () => {
  const intro = "Introduction.\n", line = "Marshes retain carbon.";
  for (const start of [intro.length, intro.length + line.length + 1]) {
    const doc = new Doc(intro + line + "\n" + line, start + line.length - 1);
    doc.beforeWrite = () => {
      doc.data.text = doc.data.text.replace(line + "\n" + line, line);
      doc.offset = intro.length + line.length - 1;
      doc.revision++;
    };
    await assert.rejects(doc.insert(), /changed/);
    assert.equal(doc.batches.length, 0);
  }
});

test("a citation never lands in another place that looks the same", async () => {
  const doc = new Doc("Marshes retain carbon. Rivers release carbon.", 21);
  const typing = () => { doc.data.text = doc.data.text.replace("Marshes", "Salt marshes"); doc.revision++; };
  // The caret goes to the next sentence while somebody types before it.
  doc.beforeWrite = () => { typing(); doc.offset = 49; };
  await assert.rejects(doc.insert(), /changed/);
  doc.offset = doc.data.text.indexOf(".") - 1;
  // Typing at the caret moves it on, past words Ibis has not read.
  doc.beforeWrite = () => { doc.data.text = doc.data.text.replace("retain carbon", "retain carbon, not carbon"); doc.offset += 12; doc.revision++; };
  await assert.rejects(doc.insert(), /changed/);
  // Also when those words end the same.
  const again = new Doc("Tides. On this coast the salt marshes and their creeks retain carbon", 68);
  again.beforeWrite = () => { again.data.text = again.data.text.replace(/\n$/, ". On this coast the salt marshes and their creeks retain carbon\n"); again.offset = again.data.text.length - 2; again.revision++; };
  await assert.rejects(again.insert(), /changed/);
  // Somebody else typing before it takes the caret along with its sentence.
  const other = new Doc("Tides. On this coast the salt marshes and their creeks retain carbon.", 68);
  other.beforeWrite = () => { other.data.text = other.data.text.replace("Tides", "High tides"); other.offset += 5; other.revision++; };
  await other.insert();
  assert.equal(other.line.value, "High tides. On this coast the salt marshes and their creeks retain carbon (Vale, 2024).");
});

test("characters that Docs strips from inserted text do not pull the next words into the bibliography", async t => {
  // InsertTextRequest.text: "Some control characters (U+0000-U+0008, U+000C-U+001F) and characters
  // from the Unicode Basic Multilingual Plane Private Use Area (U+E000-U+F8FF) will be stripped out".
  // https://developers.google.com/workspace/docs/api/reference/rest/v1/documents/request#inserttextrequest
  const odd = join(folder, "odd.bib");
  writeFileSync(odd, "@book{mora2022, author={Mora, Ines}, title={Maps \uf0b7\uf0b7\uf0b7 and tides}, year={2022}, publisher={Imaginary Press}}");
  const doc = new Doc("Cited here.\nAppendix");
  doc.offset = 10;
  const batch = doc.batch;
  doc.batch = function (body, id) {
    for (const { insertText } of body.requests) {
      if (insertText) insertText.text = insertText.text.replace(/[\u0000-\u0008\u000c-\u001f\ue000-\uf8ff]/g, "");
    }
    return batch.call(this, body, id);
  };
  const { engine: own, close } = await stepping(binary, ["--file", odd]);
  t.after(close);
  await run("insert", { style: "apa", key: "mora2022" }, doc.adapter(), own);
  doc.offset = doc.line.value.length;
  await run("bibliography", { style: "apa", defaultStyle: true }, doc.adapter(), own);
  const [{ startIndex, endIndex }] = Object.values(doc.data.names).find(n => n.name.startsWith("ibis_bibl.")).ranges;
  assert.equal(doc.data.text.slice(startIndex, endIndex), "Mora, I. (2022). Maps  and tides. Imaginary Press.");
});

test("symbols in a person's own bibliography entry do not take the text after the list", async () => {
  const doc = await Doc.cited("Cited.\nAppendix", 5);
  doc.offset = doc.line.value.length;
  await doc.command("bibliography");
  const review = await doc.command("review-bibliography");
  await doc.command("edit-bibliography", { ...review, uri: review.entries[0][0], text: "New\uf0b7\uf0b7\uf0b7" });
  assert.match(doc.data.text, /\nNew\nAppendix\n$/);
  const again = await doc.command("review-bibliography"), before = structuredClone(doc.data);
  await assert.rejects(doc.command("edit-bibliography", { ...again, uri: again.entries[0][0], text: "\uf0b7" }), /stripped/);
  assert.deepEqual(doc.data, before);
  await doc.expectNoChangesOnRefresh();
});

test("text that Docs would shorten is refused before anything changes", async () => {
  const doc = new Doc("Cited.", 5);
  const cut = async message => {
    const answer = await edit(message);
    for (const { paragraphs } of answer.step?.edits ?? []) for (const run of paragraphs.flat()) run.text += "\ue000";
    return answer;
  };
  await assert.rejects(run("insert", { style: "apa", key: "vale2024" }, doc.adapter(), cut), /stripped/);
  assert.equal(doc.batches.length, 0);
});

test("a number from Word is bound only to the note that is that citation", async () => {
  const word = new Doc("Tides", 5);
  await word.command("insert", { key: "vale2024", style: "chicago-notes-bibliography" });
  const { prefs, fields: [{ code }] } = await word.adapter().read();
  const load = async (text, ...notes) => {
    const doc = new Doc(text + "\ufffc".repeat(notes.length));
    notes.forEach((said, i) => {
      doc.data.marks[1 + text.length + i] = "n" + i;
      doc.data.notes["n" + i] = " " + said + "\n";
    });
    const field = (text, note = 1) => ({ code: code.startsWith(" ADDIN ") ? code : " ADDIN " + code.trimStart(), text, note });
    return { doc, load: (said, note, sure) => doc.adapter().importWord({ prefs, name: "Invented.docx", fields: [field(said, note)] }, false, sure) };
  };
  for (const [said, ...notes] of [["1", "In 1980 we found it.", "1"], ["1", "See 1 there.", "1"], ["1", "1", "1"],
    ["Vale 2024", "Also Vale 2024.", "Vale 2024"]]) {
    const { doc, load: bring } = await load("Tides", ...notes);
    await assert.rejects(bring(said), /missing/, notes[0]);
    assert.equal(doc.batches.length, 0);
  }
  const { doc, load: bring } = await load("Tides", "In 1980 we found it.", "1");
  await bring("1", 2);
  assert.equal((await citations(doc.adapter())).length, 1);
  // In the text a bare number could be any number.
  // One that is raised or in brackets goes in once the person has seen where.
  for (const [text, said, raised, seen] of [["In 1980", "1"], ["Table 1", "1"], ["Tides [1].", "[1]", null, "Tides [1]."],
    ["Tides1 rise in 1980.", "1", 6, "Tides1 rise in 1980."], ["Tides12 rise.", "1", [6, 7]]]) {
    const body = await load(text);
    body.doc.raised = [raised].flat();
    if (!seen) { await assert.rejects(body.load(said, 0), /missing/); continue; }
    const error = await body.load(said, 0).catch(error => error);
    assert.deepEqual(error.unsure, [seen]);
    assert.equal(body.doc.batches.length, 0);
    await body.load(said, 0, true);
    assert.equal((await body.doc.adapter().held()).fields[0].text, said);
  }
  const dotted = await load("Tides", "1.");
  await dotted.load("1");
  await assert.rejects(load("Tides", "1").then(({ doc }) => doc.adapter().importWord({ prefs, name: "a", fields: [{ id: "e1.1", code, text: "1", note: 1 }] })), /endnotes/);
});

for (const [name, kinds] of [["a list item", [4]], ["a paragraph after an equation", [2, 5]], ["a paragraph after an image or a date", [2, 6]]]) {
  test("a citation goes into " + name, async () => {
    const [kind, before] = kinds;
    const doc = new Doc(before ? "\ufffc holds" : "It holds");
    Object.assign(doc.context.DocumentApp.ElementType, { LIST_ITEM: 4, EQUATION: 5, DATE: 6, FOOTNOTE: 7 });
    doc.getCursor = () => {
      const body = { getType: () => 3, getChildIndex: () => 0 };
      const text = { getType: () => 1, getParent: () => p, asText: () => ({ getText: () => before ? " holds" : "It holds" }) };
      const children = before ? [{ getType: () => before }, text] : [text];
      const p = { getType: () => kind, getParent: () => body, getChildIndex: el => children.indexOf(el), getChild: i => children[i] };
      return { getElement: () => text, getOffset: () => before ? " holds".length : "It holds".length };
    };
    await doc.insert();
    assert.ok(doc.line.value.endsWith("holds (Vale, 2024)"));
  });
}

test("the style choice warns about comments only when the document has citations", async () => {
  const empty = await openedSidebar(new FakeDoc());
  assert.equal(empty.elements["style-comments"].textContent, "");
  const { elements, words } = await openedSidebar(await Doc.cited());
  assert.match(words.styleComments, /comments/);
  assert.equal(elements["style-comments"].textContent, words.styleComments);
});

test("the sidebar can choose a style outside the first hundred", async () => {
  const { elements: { style } } = await openedSidebar(new FakeDoc());
  const { styles } = await call(binary, [], "styles", { limit: 5000, query: "elsevier-harvard" });
  const { total } = await call(binary, [], "styles", { limit: 1 });
  assert.ok(styles.some(s => s.id === "elsevier-harvard"));
  assert.ok(style.options.some(o => o.value === "elsevier-harvard"), `${style.options.length} of ${total} styles can be chosen, up to ${style.options.at(-1).value}`);
});

test("a pending style is not used for a first citation or applied to another tab", async () => {
  const doc = new Doc();
  const { elements, words } = await openedSidebar(doc, picks());
  const { style, "use-style": useStyle } = elements;
  const chooseStyle = () => {
    style.onkeydown({ key: "ArrowDown" });
    style.value = "ieee";
    style.onchange();
    assert.equal(useStyle.hidden, false);
  };
  chooseStyle();
  await elements.cite.onclick();
  assert.equal(doc.line.value, "(Vale, 2024)", elements.status.textContent);
  assert.equal(style.value, "apa");

  chooseStyle();
  const { tab, writes } = doc;
  doc.tab = "copy-of-first";
  await useStyle.onclick();
  assert.equal(doc.writes, writes);
  assert.equal(doc.line.value, "(Vale, 2024)");
  assert.equal(elements.status.textContent, words.actionDocumentChanged);

  doc.tab = tab;
  chooseStyle();
  await useStyle.onclick();
  assert.equal(doc.line.value, "[1]", elements.status.textContent);
  assert.equal(useStyle.hidden, true);
});

test("a document with too much citation data for one request says so", async () => {
  const doc = await Doc.cited();
  // `ibis gdocs serve` answers a request over 1 MiB like this.
  const { elements, main, words } = await openedSidebar(doc, method => method === "field-review"
    && Response.json({ ok: false, error: "size" }, { status: 413 }));
  assert.equal(elements.status.textContent, words.storage, `connected: ${!main.hidden}`);
});

test("pressing Return in one note still leaves a sidebar that opens", async () => {
  const doc = new Doc();
  await doc.command("insert", { key: "vale2024", style: "chicago-notes-bibliography" });
  const get = doc.get;
  doc.get = function () {
    const data = get.call(this);
    const [note] = Object.values(data.tabs[0].documentTab.footnotes);
    note.content.push({ paragraph: { elements: [{ textRun: { content: "See also the maps.\n" } }] } });
    return data;
  };
  const { elements, main } = await openedSidebar(doc);
  assert.equal(main.hidden, false, elements.status.textContent);
});

test("a citation that went in is not reported as a failure when the list cannot be read back", async () => {
  const doc = new Doc();
  const { elements, words } = await openedSidebar(doc, picks());
  const read = doc.context.readDocument;
  doc.context.readDocument = () => {
    if (doc.batches.length) throw Error("Exception: Service Documents failed while accessing document");
    return read();
  };
  await elements.cite.onclick();
  assert.equal(doc.line.value, "(Vale, 2024)");
  assert.notEqual(elements.status.textContent, words.unavailable);
});

test("a Word document made with Zotero is not said to miss its data", async () => {
  const file = new URL("../../fixtures/zotero/word/apa.json", import.meta.url);
  const original = JSON.parse(readFileSync(file, "utf8").replaceAll("urn:ibis:document:item-", "http://zotero.org/users/local/invented/items/ITEM"));
  original.name = "Invented.docx";
  const doc = new Doc(original.fields.map(f => f.text.replaceAll("\r", "\n")).join("\n"));
  const { elements, words } = await openedSidebar(doc);
  await elements["import-word"].onchange({ target: { files: [{ size: 1, text: async () => JSON.stringify(original) }] } });
  assert.notEqual(elements.status.textContent, words.missing);
});

test("a document the person may only view does not ask to run it again", async () => {
  const doc = new Doc();
  const get = doc.get;
  // Document.revisionId: "Only populated if the user has edit access to the document."
  doc.get = function () { const { revisionId, ...data } = get.call(this); return data; };
  const { elements, words } = await openedSidebar(doc);
  assert.notEqual(elements.status.textContent, words.actionDocumentChanged);
});

const inNote = (doc, said, insert = {}) => {
  // A note somebody wrote themselves, after the first word.
  const word = doc.data.text.indexOf(" ", 2);
  doc.data.text = doc.data.text.slice(0, word) + "\ufffc" + doc.data.text.slice(word);
  doc.data.marks[word] = "own-note";
  doc.data.notes["own-note"] = said + "\n";
  Object.assign(doc, { segment: "own-note", at: said.length });
  return doc.command("insert", { key: "vale2024", ...insert });
};

test("a citation goes into a table cell and a bibliography after the table", async () => {
  const doc = new Doc("Seen.\n" + table(["Place", "Marsh maps"], ["Year", "1931"]) + "\nAfter");
  const cell = doc.data.text.indexOf("Marsh maps") + "Marsh maps".length;
  doc.at = cell;
  await doc.insert();
  assert.ok(doc.data.text.includes("Marsh maps (Vale, 2024)\n"));
  doc.at = doc.data.text.indexOf("maps");
  await assert.rejects(doc.command("bibliography"), /caret/);
  doc.at = doc.data.text.indexOf("After") - 1;
  await doc.command("bibliography");
  assert.ok(doc.data.text.includes("Marsh maps (Vale, 2024)\n"));
  assert.match(doc.data.text, /Vale, A\. \(2024\).*\n(.*\n)*After\n$/);
  await doc.expectNoChangesOnRefresh();
});

test("a citation joins the words of a note that is there, in every style", async () => {
  for (const style of ["apa", "chicago-notes-bibliography"]) {
    const doc = new Doc("Lanterns light the way");
    await inNote(doc, " As I heard it", { style });
    assert.equal(Object.keys(doc.data.notes).length, 1);
    assert.match(doc.data.notes["own-note"], /^ As I heard it \(?(Avery )?Vale, /);
    const said = structuredClone(doc.data);
    await doc.command("refresh", { style: "nature", defaultStyle: false });
    assert.match(doc.data.notes["own-note"], /^ As I heard it ?1\n$/);
    assert.equal(doc.line.value, "Lanterns\ufffc light the way");
    doc.undo();
    assert.deepEqual(doc.data, said);
    await doc.expectNoChangesOnRefresh();
  }
});

test("two citations share a note and leave it together", async () => {
  const doc = new Doc("Lanterns light the way");
  await doc.command("insert", { key: "vale2024", style: "chicago-notes-bibliography" });
  const [note] = Object.keys(doc.data.notes);
  Object.assign(doc, { segment: note, at: doc.data.notes[note].length - 1 });
  await doc.insert("fen2023");
  assert.equal(Object.keys(doc.data.notes).length, 1);
  assert.equal((await citations(doc.adapter())).length, 2);
  await doc.command("refresh", { style: "apa", defaultStyle: false });
  assert.deepEqual(doc.data.notes, {});
  assert.match(doc.line.value, /^Lanterns light the way \(Vale, 2024\).*\(Fen, 2023\)$/);
});

test("a suggestion holds the only citation without losing the chosen style", async () => {
  const doc = await Doc.cited("Maps");
  const get = doc.get, inside = doc.data.text.indexOf("Vale,") + 5;
  doc.get = () => {
    const data = get.call(doc);
    const run = data.tabs[0].documentTab.body.content[1].paragraph.elements.find(e => e.startIndex === inside);
    run.textRun.suggestedInsertionIds = ["invented"];
    return data;
  };
  await doc.command("refresh", { style: "chicago-author-date", defaultStyle: false });
  assert.ok(doc.data.text.includes("(Vale, 2024)"));
  doc.get = get;
  await doc.command("refresh", {});
  assert.ok(doc.data.text.includes("(Vale 2024)"));
});

test("a citation with a line break or a suggestion in it is left alone and the others change", async () => {
  for (const kind of ["break", "suggestion"]) {
    const doc = await Doc.cited("Maps");
    await doc.insert("fen2023");
    const inside = doc.data.text.indexOf("Vale,") + 5;
    if (kind === "break") doc.edit(inside, inside, "\n");
    else {
      const get = doc.get;
      doc.get = () => {
        const data = get.call(doc);
        const run = data.tabs[0].documentTab.body.content[1].paragraph.elements.find(e => e.startIndex === inside);
        run.textRun.suggestedInsertionIds = ["invented"];
        return data;
      };
    }
    const vale = doc.data.text.slice(doc.data.text.indexOf("(Vale"), doc.data.text.indexOf("4)") + 2);
    const result = await doc.command("refresh", { style: "chicago-author-date", defaultStyle: false });
    assert.equal(result.kept.length, 1, kind);
    assert.ok(doc.data.text.includes(vale), kind);
    assert.ok(doc.data.text.includes("(Fen 2023)"), kind);
    assert.equal((await citations(doc.adapter())).length, 2);
    assert.deepEqual((await doc.adapter().held()).fields.map(f => f.held ?? null), [kind, null]);
  }
});

test("what a person put in a citation or bibliography stays while the style changes, and is named", async () => {
  const { about, ...list } = JSON.parse(readFileSync(new URL("../../fixtures/held.json", import.meta.url)));
  assert.ok(about);
  // What stands there in Google Docs, and what the sidebar calls it.
  const link = { link: { url: "https://example.org/" } };
  const planted = {
    link: ["link", run => { run.textRun.textStyle = link; }],
    revision: ["suggestion", run => { run.textRun.suggestedInsertionIds = ["invented"]; }],
    picture: ["object", run => { delete run.textRun; run.inlineObjectElement = {}; }],
    note: ["object", run => { delete run.textRun; run.inlineObjectElement = {}; }],
  };
  const { words } = await openedSidebar(new Doc("Maps"));
  for (const [cause, { except }] of Object.entries(list)) {
    if (except?.["google-docs"]) continue;
    const [named, plant] = planted[cause];
    assert.ok(words[`held${named[0].toUpperCase()}${named.slice(1)}`], named);
    for (const place of ["body", "list"]) {
      const doc = await Doc.cited("Maps");
      await doc.insert("fen2023");
      doc.data.text = doc.data.text.replace(/\n$/, "\n\n");
      doc.offset = doc.data.text.length - 2;
      await doc.command("bibliography", {});
      const all = (await doc.adapter().held()).fields;
      const [one, other] = place === "list" ? [all.at(-1), all[0]] : [all[0], all.at(-1)];
      const inside = one.from + 3;
      doc.get = () => {
        const data = Doc.prototype.get.call(doc);
        const runs = data.tabs[0].documentTab.body.content.flatMap(l => l.paragraph?.elements ?? []);
        plant(runs.find(e => e.startIndex === inside));
        return data;
      };
      assert.equal((await doc.adapter().held()).fields.find(f => f.id === one.id).held, named);
      const { kept } = await doc.command("refresh", { style: "modern-language-association", defaultStyle: false });
      assert.deepEqual(kept.map(({ id, reason }) => [id, reason]), [[one.id, "held"]], `${cause} in ${place}`);
      delete doc.get;
      const after = (await doc.adapter().held()).fields;
      assert.equal(after.find(f => f.id === one.id).text, one.text, `${cause} in ${place}`);
      assert.notEqual(after.find(f => f.id === other.id).text, other.text, "the rest changes");
    }
  }
});

test("a damaged citation never miscounts the others", async () => {
  const doc = await Doc.cited("Maps");
  const [name] = Object.entries(doc.data.names).find(([, n]) => n.name.includes(".0."));
  delete doc.data.names[name];
  await assert.rejects(doc.insert("fen2023"), /couldn’t read citation 1 .*Vale, 2024/);
  assert.equal(doc.line.value, "Maps (Vale, 2024)");
  // Its advice works: without the damaged one, everything goes on.
  doc.edit(5, 5 + " (Vale, 2024)".length);
  doc.offset = 4;
  await doc.insert("fen2023");
  assert.equal(doc.line.value, "Maps (Fen, 2023)");
  const numbered = new Doc("Maps");
  await numbered.command("insert", { key: "vale2024", style: "nature" });
  const [lost] = Object.entries(numbered.data.names).find(([, n]) => n.name.includes(".0."));
  delete numbered.data.names[lost];
  await assert.rejects(numbered.command("insert", { key: "fen2023", style: "nature" }), /couldn’t read|refused/);
  assert.equal(numbered.line.value, "Maps1");
});

test("a raised number stays apart from the one after it", async () => {
  const doc = new Doc("Lanterns light the way");
  await doc.command("insert", { key: "vale2024", style: "nature" });
  doc.at = doc.data.text.indexOf("1");
  await doc.insert("fen2023");
  assert.equal(doc.line.value, "Lanterns light the way1 2");
});

test("a long document writes only what changed, and Undo takes it back at once", async () => {
  const doc = new Doc("Start");
  for (let i = 0; i < 6; i++) await doc.insert(i % 2 ? "fen2023" : "vale2024");
  const before = structuredClone(doc.data);
  const listed = await citations(doc.adapter());
  const original = listed[3];
  await doc.command("revise", { original, field: original.id, references: located(original, [{ term: "page", value: "8" }]) });
  const batch = doc.batches.at(-1);
  assert.equal(batch.filter(r => r.insertText).length, 1);
  assert.equal(new Set(batch.filter(r => r.createNamedRange).map(r => r.createNamedRange.name.split(".")[0])).size, 1);
  doc.undo();
  assert.deepEqual(doc.data, before);
});

/** What the sidebar offers for a tab it has seen before. */
async function offered(doc, known) {
  const base = await doc.adapter().held();
  const seen = citationsSeen(base, known);
  return { seen, ...plainCitations(base, seen, doc.context.findPlain(structuredClone(base), [...new Set(seen.map(f => f.text))])) };
}
async function repair(doc, plain) {
  const call = (name, ...args) => Promise.resolve(structuredClone(doc.context[name](...structuredClone(args))));
  return run("refresh", { style: "apa", defaultStyle: true }, googleDocument(call, engine.call, plain), edit);
}

test("a citation that was cut and pasted comes back as itself, and a copy as another", async () => {
  const doc = new Doc("Maps of the marsh.\nLater, someone wrote it down");
  doc.at = "Maps of the marsh".length + 1;
  await doc.insert("vale2024", "7");
  const { seen, plain: none } = await offered(doc, []);
  assert.deepEqual(none, []);
  const from = doc.data.text.indexOf(" (Vale"), words = " (Vale, 2024, p. 7)";
  doc.edit(from, from + words.length);
  assert.deepEqual(await citations(doc.adapter()), []);
  doc.paste(doc.data.text.length - 1, words);
  const { plain, seen: still } = await offered(doc, seen);
  assert.equal(plain.length, 1);
  assert.equal(plain[0].id, seen[0].id);
  assert.equal((await citations(doc.adapter())).length, 0, "nothing is live before a person says so");
  await repair(doc, plain);
  const [back] = await citations(doc.adapter());
  assert.deepEqual([back.id, back.text, back.items[0].locator], [seen[0].id, words.trim(), "7"]);
  doc.paste(doc.data.text.length - 1, words);
  const copy = await offered(doc, still);
  assert.equal(copy.plain.length, 1);
  assert.notEqual(copy.plain[0].id, back.id);
  await repair(doc, copy.plain);
  assert.equal((await citations(doc.adapter())).length, 2);
  assert.deepEqual((await offered(doc, copy.seen)).plain, []);
});

test("copies in a caption and note keep their own places through Undo", async () => {
  const doc = await Doc.cited("Maps");
  const { seen } = await offered(doc, []);
  const words = seen[0].text;
  doc.paste(doc.data.text.length - 1, "\nFigure 1. " + words + "\ufffc");
  doc.data.marks[doc.data.text.length - 2] = "note";
  doc.data.notes.note = " See " + words + "\n";
  const copies = await offered(doc, seen);
  assert.equal(copies.plain.length, 2);
  await repair(doc, copies.plain);
  const before = await doc.adapter().held();
  assert.equal(new Set(before.fields.map(f => f.id)).size, 3);
  await doc.command("refresh", { style: "ieee", defaultStyle: false });
  const { from, to } = (await doc.adapter().held()).fields[1];
  doc.edit(from, to);
  await doc.command("undo");
  const after = await doc.adapter().held();
  assert.deepEqual(after.fields.map(f => [f.code, f.text, f.note]),
    [before.fields[0], before.fields[2]].map(f => [f.code, f.text, f.note]));
});

test("a pasted number comes back only beside its own words", async () => {
  const doc = new Doc("The marsh was mapped by lantern light");
  await doc.command("insert", { key: "vale2024", style: "ieee" });
  const { seen } = await offered(doc, []);
  const cited = "The marsh was mapped by lantern light [1]";
  assert.equal(doc.line.value, cited);
  doc.edit(1, 1 + cited.length, "Another line [1]");
  assert.deepEqual((await offered(doc, seen)).plain, []);
  doc.edit(1, 1 + "Another line [1]".length, cited);
  const { plain } = await offered(doc, seen);
  assert.deepEqual(plain.map(({ text }) => text), ["[1]"]);
});

test("a repair is refused when the words moved since the person saw them", async () => {
  const doc = await Doc.cited("Maps");
  const { seen } = await offered(doc, []);
  const said = doc.line.value;
  doc.edit(1, 1 + said.length, said);
  const { plain } = await offered(doc, seen);
  assert.equal(plain.length, 1);
  const call = (name, ...args) => {
    if (name === "applyEdits") doc.edit(1, 1, "More ");
    return Promise.resolve(structuredClone(doc.context[name](...structuredClone(args))));
  };
  await assert.rejects(run("refresh", { style: "apa", defaultStyle: true }, googleDocument(call, engine.call, plain), edit), /changed/);
  assert.equal(doc.line.value, "More " + said);
  assert.deepEqual(doc.data.names, {});
});

test("one Save preserves both pages of a grouped citation and Undo restores both", async () => {
  const doc = new Doc("Atlas");
  await doc.command("insert", { resolvedReferences: oakAndReed() });
  const { elements } = await openedSidebar(doc);
  const body = citationBody(elements);
  const rows = body.children.filter(el => el.className === "page");
  const [oak, reed] = rows.map(row => row.children[0]);
  oak.value = "17";
  reed.value = "41";
  const save = body.children.at(-1);
  assert.equal(save.disabled, true);
  body.oninput();
  assert.equal(save.disabled, false);
  assert.ok(rows.every(row => row.children.length === 2 && row.children[1].disabled));
  await save.onclick();
  assert.match(doc.line.value, /Oak, 2020, p. 17; Reed, 2020, p. 41/, elements.status.textContent);
  await doc.command("undo");
  assert.match(doc.line.value, /Oak, 2020; Reed, 2020/);
});

test("the list follows what a person changed in the text, but keeps a page being typed", async () => {
  const doc = await Doc.cited("Maps");
  const { elements, document } = await openedSidebar(doc);
  const [page] = pageRow(elements).children;
  const save = citationBody(elements).children.at(-1);
  assert.equal(elements.citations.children[0].children[0].textContent, "(Vale, 2024)");
  doc.offset = doc.line.value.length;
  await doc.insert("fen2023");
  // The list starts checking for edits as the pointer enters the sidebar.
  const checking = document.documentElement.onmouseenter();
  elements.citations.children[0].open = true;
  page.value = "27";
  page.focus();
  await checking;
  await document.documentElement.onmouseenter();
  assert.equal(elements.citations.children.length, 2, "the other person's citation appears before Save");
  assert.equal(pageRow(elements).children[0], page);
  assert.equal(document.activeElement, page);
  assert.equal(page.value, "27");
  assert.equal(elements.citations.children[0].open, true);
  await save.onclick();
  assert.match(doc.line.value, /\(Vale, 2024, p\. 27\).*\(Fen, 2023\)/);
  assert.equal(elements.citations.children.length, 2);
  const again = await openedSidebar(await Doc.cited("Maps"));
  const other = again.elements.citations;
  assert.equal(other.children.length, 1);
  await again.document.documentElement.onmouseenter();
  assert.equal(other.children[0].children[0].textContent, "(Vale, 2024)");
});

test("a citation replaced by hand leaves the list when the person comes back to it", async () => {
  const doc = await Doc.cited("Maps");
  const { elements, document, words } = await openedSidebar(doc);
  doc.edit(1, 1 + doc.line.value.length, "My own words");
  await document.documentElement.onmouseenter();
  assert.equal(elements.citations.children[0].textContent, words.nothingCited);
  assert.equal(elements.status.textContent, "");
});

test("an edited locator holds its changed citation until the draft is cleared", async () => {
  const doc = await Doc.cited("Maps");
  const { elements, document, words } = await openedSidebar(doc);
  const [page] = pageRow(elements).children;
  const initial = page.value;
  page.value = "27";
  doc.edit(1, 1 + doc.line.value.length, "My own words");
  await document.documentElement.onmouseenter();
  assert.equal(pageRow(elements).children[0], page);
  assert.equal(page.value, "27");

  page.value = initial;
  await document.documentElement.onmouseenter();
  assert.equal(elements.citations.children[0].textContent, words.nothingCited);
});

test("the sidebar repairs, leaves and unlinks", async () => {
  const doc = await Doc.cited("Maps");
  const kept = new Map();
  const { elements } = await openedSidebar(doc, undefined, kept);
  assert.equal(elements["plain-area"].hidden, true);
  const said = doc.line.value;
  doc.edit(1, 1 + said.length, said);
  const again = (await openedSidebar(doc, undefined, kept)).elements;
  assert.equal(again["plain-area"].hidden, false);
  const actions = () => again.plain.children.find(el => el.className === "actions").children;
  await actions()[0].onclick();
  assert.equal(again["plain-area"].hidden, true, again.status.textContent);
  assert.equal((await citations(doc.adapter())).length, 1);
  doc.edit(1, 1 + said.length, said);
  const third = (await openedSidebar(doc, undefined, kept)).elements;
  await third.plain.children.find(el => el.className === "actions").children[1].onclick();
  assert.equal(third["plain-area"].hidden, true);
  assert.equal((await openedSidebar(doc, undefined, kept)).elements["plain-area"].hidden, true, "asks once");
  await doc.insert("fen2023");
  const last = (await openedSidebar(doc, undefined, kept)).elements;
  await last.unlink.onclick();
  const text = doc.line.value;
  await last["unlink-ask"].children[1].onclick();
  assert.equal(doc.line.value, text);
  assert.deepEqual(doc.data.names, {});
  assert.equal(last["plain-area"].hidden, true, "unlinked on purpose");
});

test("one lost citation inside another's words is not repaired twice", async () => {
  const known = [["a", "Smith (2020)"], ["b", "(2020)"]].map(([id, text]) => ({ id, text, code: `X {"citationItems":[{"id":"${id}"}]}`, around: ["", ""] }));
  const spot = (text, from) => ({ text, from, to: from + text.length, segment: null, around: ["", ""] });
  const { plain } = plainCitations({ fields: [] }, known, [spot("Smith (2020)", 4), spot("(2020)", 10)]);
  assert.deepEqual(plain.map(({ id }) => id), ["a"]);
  const doc = new Doc("As Smith (2020) argued");
  const base = doc.context.readDocument();
  const both = [spot("Smith (2020)", 4), spot("(2020)", 10)].map((s, i) => ({ ...s, id: "x" + i, at: s.from, code: known[i].code }));
  assert.equal(doc.context.applyEdits(base, null, "prefs", [], {}, both), false);
  assert.equal(doc.line.value, "As Smith (2020) argued");
});

test("words a person put over a citation are never offered as that work", async () => {
  const doc = await Doc.cited("Maps");
  const from = doc.data.text.indexOf("Vale");
  doc.edit(from + 1, from + 4, "ile");
  doc.edit(from, from + 1, "");
  doc.paste(doc.data.text.length - 1, " and " + doc.data.text.slice(from - 1, doc.data.text.indexOf(")") + 1));
  assert.deepEqual((await offered(doc, [])).plain, []);
});

test("a citation goes into the note the caret is in, whatever else says the same", async () => {
  const doc = new Doc("One\ufffc two\ufffc");
  doc.data.marks = { 4: "n1", 9: "n2" };
  doc.data.notes = { n1: " See Smith \ufffc\n", n2: " See Smith\n" };
  Object.assign(doc, { segment: "n1", at: 10 });
  await assert.rejects(doc.insert(), /caret/);
  doc.edit(10, 10, " alone", "n2");
  await doc.insert();
  assert.match(doc.data.notes.n1, /\(Vale, 2024\)/);
  assert.equal(doc.data.notes.n2, " See Smith alone\n");
});
