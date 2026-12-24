// SPDX-License-Identifier: MIT
// The real Apps Script source, shared client and Rust fields command.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import vm from "node:vm";
import { FakeDoc, mountSidebar } from "./fake.mjs";
import { call, citations, documentStyle, fields, run, survey, returnToWord } from "../word/client.mjs";
import { googleDocument } from "./gdocs.mjs";
import { pickerSession } from "../word/session.mjs";

const folder = mkdtempSync(join(tmpdir(), "ibis-google-docs-"));
after(() => rmSync(folder, { recursive: true, force: true }));
process.env.IBIS_CONFIG_DIR = join(folder, "config");
process.env.IBIS_TEST_PROFILE = "1";
const bib = join(folder, "invented.bib");
const binary = process.env.IBIS || "ibis";
writeFileSync(bib, [
  "@book{vale2024, author={Vale, Avery}, title={Lanterns of the North}, year={2024}, publisher={Imaginary Press}}",
  "@article{fen2023, author={Fen, Rowan}, title={Clouds over invented hills}, journal={Journal of Made-up Weather}, year={2023}, volume={4}, pages={1--9}}",
].join("\n"));
const ibis = params => fields(binary, ["--file", bib], params);

class Doc extends FakeDoc {
  adapter() {
    return googleDocument(async (name, ...args) => {
      if (name === "applyEdits") {
        this.writes++;
        this.beforeWrite?.();
      }
      return structuredClone(this.context[name](...structuredClone(args)));
    }, (method, params) => call(binary, ["--file", bib], method, params));
  }
  command(command, values = {}) {
    return run(command, { style: "apa", defaultStyle: true, ...values }, this.adapter(), ibis);
  }
  insert(key = "vale2024", page) { return this.command("insert", { key, page }); }
}

test("a fresh tab can read a copy without properties and cannot commit the source snapshot", async () => {
  const doc = new Doc();
  await doc.insert();
  const original = await citations(doc.adapter());
  const old = doc.context.readDocument();
  doc.id = "another-document";
  assert.equal(doc.context.applyEdits(old, null, old.prefs, [], {}), false);
  doc.tab = "another-tab";
  assert.deepEqual(await citations(doc.adapter()), original);
  delete doc.data.names[Object.keys(doc.data.names).at(-1)];
  await assert.rejects(doc.command("refresh"), /missing/);
});

test("notes and text restyle through the same refresh and retain the page", async () => {
  const doc = new Doc();
  await doc.command("insert", { key: "vale2024", page: "7", style: "chicago-notes-bibliography" });
  assert.equal((await citations(doc.adapter()))[0].note, 1);
  assert.equal((await doc.command("refresh")).written, 0);
  await doc.command("refresh", { style: "apa", defaultStyle: false });
  assert.equal(doc.line.value, "(Vale, 2024, p. 7)");
});

test("spaces, neighbours and hand-edited wording come through a note style and back", async () => {
  const doc = new Doc("Lanterns light the way");
  await doc.insert();
  await doc.insert("fen2023");
  const text = "Lanterns light the way (Vale, 2024) (Fen, 2023)";
  assert.equal(doc.line.value, text);
  // A person's own words move with their citation, both ways.
  const edited = text.replace("Vale", "Reed");
  doc.data.text = doc.data.text.replace(text, edited);
  const to = (style) => doc.command("refresh", { style, defaultStyle: false });
  doc.get = () => {
    const data = Doc.prototype.get.call(doc);
    for (const { textRun } of data.tabs[0].documentTab.body.content[0].paragraph.elements) {
      if (textRun) textRun.textStyle = { link: { url: "https://example.org/reed" } };
    }
    return data;
  };
  await to("chicago-notes-bibliography");
  delete doc.get;
  assert.ok(doc.batches.at(-1).some(r => r.updateTextStyle?.range.segmentId && r.updateTextStyle.textStyle.link));
  assert.equal(doc.line.value, "Lanterns light the way\ufffc\ufffc");
  assert.deepEqual((await citations(doc.adapter())).map(c => c.note), [1, 2]);
  assert.ok(Object.values(doc.data.notes).includes(" (Reed, 2024)\n"));
  assert.equal((await doc.command("refresh")).written, 0);
  await to("apa");
  assert.equal(doc.line.value, edited);
  assert.deepEqual(doc.data.notes, {});
  // What a person writes in a note keeps it: around the citation, or in its place.
  await to("chicago-notes-bibliography");
  const [first, second] = Object.values(doc.data.marks);
  doc.data.notes[first] = " Reed, as I put it. See also the maps.\n";
  doc.data.notes[second] = doc.data.notes[second].replace("\n", " See also the maps.\n");
  const said = Object.values(doc.data.notes);
  await to("apa");
  assert.equal(doc.line.value, "Lanterns light the way\ufffc\ufffc");
  assert.deepEqual(Object.values(doc.data.notes), said);
});

test("the shared placement steps, bibliography formatting and metadata undo together", async () => {
  const doc = new Doc("📚");
  await doc.insert();
  const before = await doc.adapter().read();
  await doc.command("bibliography");
  const batch = doc.batches.at(-1);
  assert.ok(batch.some(r => r.updateParagraphStyle?.paragraphStyle.namedStyleType === "HEADING_1"));
  assert.ok(batch.some(r => r.updateParagraphStyle?.paragraphStyle.indentStart.magnitude === 36));
  assert.ok(batch.some(r => r.updateTextStyle?.textStyle.italic));
  assert.equal((await doc.command("refresh")).written, 0);
  doc.undo();
  assert.deepEqual(await doc.adapter().read(), before);
});

test("stale caret, tab, revision and rejected batch leave surrounding Unicode and ranges alone", async () => {
  const doc = new Doc("📚 Atlas", 2);
  for (const change of [() => doc.offset++, () => doc.tab += "x", () => doc.revision++]) {
    doc.beforeWrite = change;
    await assert.rejects(doc.insert(), /changed/);
  }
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
    const doc = new Doc("Lanterns light the way");
    await doc.insert();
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

test("a blank note somebody else just made stays when a restyle fails", async () => {
  const doc = new Doc("Lanterns light the way");
  await doc.insert();
  doc.batch = (_, id) => {
    const location = { tabId: doc.tab, index: 3 };
    const theirs = { writeControl: { requiredRevisionId: String(doc.revision) }, requests: [{ createFootnote: { location } }] };
    FakeDoc.prototype.batch.call(doc, theirs, id);
    throw Error("Docs refused");
  };
  await assert.rejects(doc.command("refresh", { style: "chicago-notes-bibliography", defaultStyle: false }), /Docs refused/);
  assert.equal(Object.keys(doc.data.notes).length, 1);
});

test("a restyle that loses Ibis at any question asks Docs for nothing", async () => {
  for (let answers = 0; ; answers++) {
    assert.ok(answers < 50, "the restyle never finished");
    const doc = new Doc("Lanterns light the way");
    await doc.insert();
    doc.batches.length = 0;
    let left = answers;
    const dying = params => left-- > 0 ? ibis(params) : Promise.reject(Error("Ibis is gone"));
    const values = { style: "chicago-notes-bibliography" };
    const error = await run("refresh", values, doc.adapter(), dying).then(() => null, error => error);
    if (!error) {
      assert.ok(answers > 1 && doc.batches.length);
      return;
    }
    assert.match(error.message, /Ibis is gone/);
    assert.equal(doc.batches.length, 0);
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
  assert.equal((await doc.command("refresh")).written, 0);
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
    assert.equal((await doc.command("refresh")).written, 0);
    const style = name === "notes" ? "apa" : "chicago-notes-bibliography";
    await doc.command("refresh", { style, defaultStyle: false });
    assert.equal(await documentStyle(doc.adapter()), style);
    assert.equal((await doc.command("refresh")).written, 0);
    doc.undo();
    if (name !== "notes") doc.undo(); // The separate blank-reference batch.
    assert.deepEqual(await doc.adapter().read(), before);
    const [, second] = await citations(doc.adapter());
    await doc.command("revise", { original: second, field: second.id, index: 0, page: "41" });
    const returned = await doc.adapter().read();
    let result;
    const word = { read: () => original, apply: (_, answer) => { result = answer; return {}; } };
    await returnToWord(word, returned, ibis);
    assert.ok(result.edits[1].text.includes("41"));
    assert.ok(result.edits.at(-1).code.startsWith(" ADDIN ZOTERO_BIBL "));
    assert.deepEqual(result.edits.map(e => e.expect), original.fields.map(f => f.code));
    original.fields[0].text += "!";
    await assert.rejects(returnToWord(word, returned, ibis), /changed/);
  });
}

test("insert at the caret creates one named citation and leaves the caret after it", async () => {
  const doc = new Doc();
  await doc.insert("vale2024", "7");
  assert.equal(doc.line.value, "(Vale, 2024, p. 7)");
  assert.equal(doc.offset, doc.line.value.length);
  const [item] = await citations(doc.adapter());
  assert.equal(item.items[0].locator, "7");
  assert.ok(Object.values(doc.data.names).some(r => r.name.startsWith("ibis_" + item.id + ".")));
  assert.match(item.code, /^ZOTERO_ITEM CSL_CITATION /);
  assert.equal(doc.writes, 1);
});

test("inserting inside a linked, styled run clears formatting only inside the insertion", async () => {
  const doc = new Doc("Weather shifted.", 7);
  await doc.insert();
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
  await doc.command("revise", { original, field: original.id, index: 0, page: "9" });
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
  assert.deepEqual(await doc.command("refresh"), { written: 0, changed: [], kept: [] });
  assert.equal(doc.writes, 2);
  const [original] = await citations(doc.adapter());
  await doc.command("revise", { original, field: original.id, index: 0, page: "41" });
  assert.equal(doc.line.value, "(Vale, 2024, p. 41) (Fen, 2023)");
  assert.equal(doc.writes, 3);
  const [first, second] = await citations(doc.adapter());
  assert.equal(first.id, original.id);
  assert.equal(first.items[0].locator, "41");
  assert.equal(second.text, "(Fen, 2023)");
});

test("a CSL sub verbo locator reopens with its picker term", async () => {
  const doc = new Doc();
  await doc.insert();
  const [first] = await citations(doc.adapter());
  await doc.command("revise", { original: first, field: first.id, index: 0, locator: { term: "sub-verbo", value: "fog" } });
  const [original] = await citations(doc.adapter());
  assert.equal(original.items[0].label, "sub-verbo");
});

test("insertions are read in document order even when made backwards", async () => {
  const doc = new Doc("A. B.");
  await doc.insert();
  doc.offset = 1;
  await doc.insert("fen2023");
  assert.deepEqual((await citations(doc.adapter())).map(c => c.text), ["(Fen, 2023)", "(Vale, 2024)"]);
  assert.equal(doc.line.value, "A (Fen, 2023). B. (Vale, 2024)");
});

test("bibliography uses one range under its heading with italics and hanging indents", async () => {
  const doc = new Doc();
  await doc.insert();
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
  assert.equal((await doc.command("refresh")).written, 0);
  await assert.rejects(doc.command("bibliography"), /bibl/);
  assert.equal(doc.writes, 3);
});

test("APA to Chicago author-date rewrites two citations and the list in one write call", async () => {
  const doc = new Doc();
  await doc.insert();
  await doc.insert("fen2023");
  await doc.command("bibliography");
  const result = await doc.command("refresh", { style: "chicago-author-date", defaultStyle: false });
  assert.equal(result.written, 3);
  assert.equal(doc.writes, 4);
  assert.equal(doc.line.value, "(Vale 2024) (Fen 2023)");
  assert.equal(await documentStyle(doc.adapter()), "chicago-author-date");
  assert.equal(doc.data.text.trimEnd().split("\n").length, 5);
  assert.equal((await doc.command("refresh")).written, 0);
  assert.equal(doc.writes, 4);
});

test("Keep preserves the hand-edited named range and Restore replaces only that range", async () => {
  const doc = new Doc();
  await doc.insert();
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
  const doc = new Doc();
  await doc.insert();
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
  await assert.rejects(run("insert", { key: "vale2024", style: "apa" }, doc.adapter(), ibis, () => {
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
    await assert.rejects(doc.command("refresh"), /missing/);
  }
  assert.equal(doc.writes, 2);
});

test("a virtual placeholder spends no write permission until Apps Script is called", async () => {
  const doc = new Doc();
  const events = [];
  doc.beforeWrite = () => events.push("apply");
  const insert = key => run("insert", { key, style: "apa" }, doc.adapter(), ibis, () => { events.push("begin"); });
  await assert.rejects(insert("missing"));
  assert.deepEqual(events, []);
  await insert("vale2024");
  assert.deepEqual(events, ["begin", "apply"]);
});

test("unknown references leave no placeholder for either placement", async () => {
  const doc = new Doc();
  for (const style of ["apa", "chicago-notes-bibliography"]) {
    await assert.rejects(doc.command("insert", { key: "missing", style }));
  }
  assert.equal(doc.writes, 0);
  assert.equal(doc.line.value, "");
});

test("Unicode range pieces reassemble and overflow is refused before any text changes", () => {
  const doc = new Doc("x");
  const code = "🌤".repeat(5500);
  const field = { id: "large", code, from: 1, to: 2 };
  const requests = [];
  doc.context.anchor_(requests, doc.tab, field, "prefs", null);
  assert.ok(requests.length > 1);
  doc.batch({ requests, writeControl: { requiredRevisionId: "1" } }, doc.id);
  assert.equal(doc.context.readDocument().fields[0].code, code);
  assert.throws(() => doc.context.anchor_([], doc.tab, { ...field, id: "x".repeat(256) }, "prefs", null), /storage/);
  assert.equal(doc.line.value, "x");
});

test("a lost Docs reply is uncertain only once the host write starts", async () => {
  const doc = new Doc();
  let began = false;
  await assert.rejects(run("insert", { style: "apa", key: "absent" }, doc.adapter(), ibis,
    () => { began = true; }));
  assert.equal(began, false);
  const before = [];
  const adapter = googleDocument(async name => {
    before.push(name);
    if (name === "applyEdits") throw Error("lost reply");
    return structuredClone(doc.context[name]());
  }, async () => ({ steps: [{ step: "insert-field" }] }));
  await assert.rejects(run("insert", { style: "apa", key: "vale2024" }, adapter, ibis,
    () => before.push("begin")), /lost reply/);
  assert.deepEqual(before, ["readDocument", "begin", "applyEdits"]);
});

test("a lost reply after a Docs commit leaves one citation and one unknown receipt across reconnect", async () => {
  const doc = new Doc();
  const receipts = [];
  const delivery = "c".repeat(32);
  const call = async (_, { frame, acknowledge }) => {
    if (acknowledge) return null;
    if (frame.method === "picker/delivery-receipt") receipts.push(frame.params);
    const result = frame.method === "library/open" ? { state: { revision: 1 } } : { word: {} };
    return { jsonrpc: "2.0", id: frame.id, result };
  };
  const session = pickerSession(() => ({ language: "en-US" }), call, "unavailable");
  const adapter = googleDocument(async (name, ...args) => {
    const result = structuredClone(doc.context[name](...structuredClone(args)));
    if (name === "applyEdits") throw Error("lost reply");
    return result;
  }, async () => ({ steps: [{ step: "insert-field" }] }));
  await assert.rejects(session.deliver({ delivery }, (_, beginWrite) =>
    run("insert", { style: "apa", key: "vale2024" }, adapter, ibis, beginWrite)), { unconfirmed: true });
  session.close();
  await session.open();
  assert.equal((await doc.command("refresh")).written, 0);
  assert.equal(doc.batches.length, 1);
  assert.equal(doc.line.value, "(Vale, 2024)");
  assert.equal(receipts.length, 1);
  assert.equal(receipts[0].delivery, delivery);
  assert.deepEqual(receipts[0].effect, { outcome: "unknown", uncertainty: "word-field" });
});

test("the packaged sidebar forgets expired permission and reconnects only on request", async () => {
  const dir = join(folder, "build");
  execFileSync(process.execPath, [join(import.meta.dirname, "build.mjs"), "en-US", dir], { env: { ...process.env, IBIS: binary }, stdio: "inherit" });
  assert.deepEqual(readdirSync(dir).sort(), ["Code.js", "appsscript.json", "sidebar.html"]);
  const html = readFileSync(join(dir, "sidebar.html"), "utf8");
  const js = html.split('<script type="module">')[1].split("</script>")[0];
  assert.doesNotMatch(js, /(?:^import |^export |node:child_process|\/\* ibis \*\/)/m);
  for (const value of ["function run(", "function pickerSession(", "function googleDocument(", "Connect to Ibis"]) assert.ok(js.includes(value));
  new vm.Script(js);
  new vm.Script(readFileSync(join(dir, "Code.js"), "utf8"));
  const doc = new FakeDoc("", 0, readFileSync(join(dir, "Code.js"), "utf8"));
  const events = [], requests = [];
  let expired = false, changes;
  const { elements, main, document } = await mountSidebar(html, doc, events, (url, options) => {
    const { method, params } = JSON.parse(options.body);
    requests.push(method ?? "pair");
    const ok = data => Response.json({ ok: true, data });
    if (url.endsWith("/pair")) return ok({ token: "invented" });
    assert.equal(options.headers.Authorization, "Bearer invented");
    if (expired) return Response.json({ ok: false, error: "token" }, { status: 401 });
    if (method === "styles") return ok({ styles: [{ id: "apa", title: "APA" }] });
    if (method === "changes") return new Response(new ReadableStream({ start(controller) { changes = controller; } }));
    if (method === "disconnect") return ok(null);
    const { id, method: turn } = params.frame;
    const state = { revision: id, screen: { sections: [], actions: [] }, citation: [], status: [] };
    return ok({ id, jsonrpc: "2.0", result: turn === "library/open" ? { state } : state });
  });
  const { connect, query, disconnect } = elements;
  assert.deepEqual(events, []);
  await connect.onclick();
  assert.equal(main.hidden, false, elements.status.textContent);
  assert.equal(document.activeElement, query);
  assert.deepEqual(events, ["readDocument"]);
  assert.equal(doc.context.pairingToken, undefined);
  assert.equal(doc.context.savePairing, undefined);
  assert.deepEqual(doc.data.names, {});
  // A lost stream closes the picker, while the sidebar grant remains usable.
  const first = changes;
  first.error(Error("interrupted"));
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(main.hidden, false);
  query.value = "Lantern";
  await query.oninput();
  assert.notEqual(changes, first);
  expired = true;
  query.value = "Invented";
  await query.oninput();
  assert.equal(main.hidden, true);
  assert.equal(document.activeElement, connect);
  assert.equal(query.value, "");
  assert.equal(requests.filter(method => method === "pair").length, 1);
  expired = false;
  await connect.onclick();
  await disconnect.onclick();
  assert.equal(requests.at(-1), "disconnect");
  assert.equal(main.hidden, true);
});

test("the ping probe accepts messages only from the pinned popup and sidebar windows", async () => {
  const origin = "https://invented-script.googleusercontent.com", site = "https://ibiscite.org";
  const calls = [];
  const peer = { postMessage: (data, to) => calls.push([data, to]) };
  const nodes = { origin: {}, result: {}, popup: {}, direct: {} };
  let listen;
  const window = { addEventListener(name, handler) { assert.equal(name, "message"); listen = handler; }, open: () => peer };
  const fetch = async url => {
    assert.equal(url, "http://127.0.0.1:37478/ping");
    return { status: 200, text: async () => "pong" };
  };
  const file = path => readFileSync(new URL("spike/" + path, import.meta.url), "utf8");
  vm.runInNewContext(file("Ping.html").split("<script>")[1].split("</script>")[0], {
    window, self: { origin }, document: { getElementById: id => nodes[id] }, fetch,
  });
  await nodes.direct.onclick();
  assert.equal(nodes.result.textContent, "200 pong");
  nodes.popup.onclick();
  listen({ origin, source: peer, data: "ready" });
  listen({ origin: site, source: {}, data: "ready" });
  assert.equal(calls.length, 0);
  listen({ origin: site, source: peer, data: "ready" });
  assert.deepEqual(calls.pop(), ["ping", site]);
  const button = { disabled: true };
  vm.runInNewContext(file("gdocs-ping.js").replace("https://replace-me.invalid", origin), {
    window, opener: peer, document: { querySelector: name => name === "button" ? button : {} }, fetch,
  });
  assert.deepEqual(calls.pop(), ["ready", origin]);
  listen({ origin: site, source: peer, data: "ping" });
  listen({ origin, source: {}, data: "ping" });
  assert.equal(button.disabled, true);
  listen({ origin, source: peer, data: "ping" });
  assert.equal(button.disabled, false);
  await button.onclick();
  assert.deepEqual(structuredClone(calls.pop()), [{ ping: "200 pong" }, origin]);
});
