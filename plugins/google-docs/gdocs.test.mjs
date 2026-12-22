// SPDX-License-Identifier: MIT
// The real Apps Script source, shared client and Rust fields command.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import vm from "node:vm";
import { FakeDoc } from "./fake.mjs";
import { citations, documentStyle, fields, run, returnToWord } from "../word/client.mjs";
import { googleDocument } from "./gdocs.mjs";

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
    }, async (method, params) => {
      if (method === "fields") return ibis(params);
      assert.equal(method, "placement");
      const { insert } = params;
      const steps = insert.kind === "bibliography" ? [
        { step: "paragraph-after" }, { step: "paragraph-before", text: insert.heading, style: -2 },
      ] : [];
      return [...steps, { step: "insert-field", ...insert }];
    });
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
  assert.equal(doc.context.applyEdits(old, null, old.prefs, [], null), false);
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

test("build inlines the real client, session and words with no browser imports", () => {
  const dir = join(folder, "build");
  execFileSync(process.execPath, [join(import.meta.dirname, "build.mjs"), "en-US", dir], { env: { ...process.env, IBIS: binary } });
  assert.deepEqual(readdirSync(dir).sort(), ["Code.js", "appsscript.json", "sidebar.html"]);
  const html = readFileSync(join(dir, "sidebar.html"), "utf8");
  const js = html.split('<script type="module">')[1].split("</script>")[0];
  assert.doesNotMatch(js, /(?:^import |^export |node:child_process|\/\* ibis \*\/)/m);
  for (const value of ["function run(", "function pickerSession(", "function googleDocument(", "Connect to Ibis"]) assert.ok(js.includes(value));
  new vm.Script(js);
  new vm.Script(readFileSync(join(dir, "Code.js"), "utf8"));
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
