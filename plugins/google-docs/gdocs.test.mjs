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
import { citations, documentStyle, fields, run, survey } from "../word/client.mjs";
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
    });
  }
  command(command, values = {}) {
    return run(command, { style: "apa", defaultStyle: true, ...values }, this.adapter(), ibis);
  }
  insert(key = "vale2024", page) { return this.command("insert", { key, page }); }
}

test("insert at the caret creates one named citation and leaves the caret after it", async () => {
  const doc = new Doc();
  await doc.insert("vale2024", "7");
  assert.equal(doc.line.value, "(Vale, 2024, p. 7)");
  assert.equal(doc.cursor.getOffset(), doc.line.value.length);
  const [item] = await citations(doc.adapter());
  assert.equal(item.items[0].locator, "7");
  assert.ok(doc.named.has("ibis_" + item.id));
  assert.match(item.code, /^ZOTERO_ITEM CSL_CITATION /);
  assert.equal(doc.writes, 1);
});

test("inserting inside a linked, styled run preserves both sides and clears inherited formatting", async () => {
  const doc = new Doc("Weather shifted.", 7);
  doc.line.setLinkUrl(0, 15, "https://example.org/sky").setBold(0, 15, true);
  await doc.insert();
  assert.equal(doc.line.value, "Weather (Vale, 2024) shifted.");
  for (const pos of [0, 6, doc.line.value.length - 1]) {
    assert.equal(doc.line.styles[pos].link, "https://example.org/sky");
    assert.equal(doc.line.styles[pos].bold, true);
  }
  for (const pos of [7, 8]) {
    assert.equal(doc.line.styles[pos].link, null);
    assert.equal(doc.line.styles[pos].bold, false);
  }
});

test("paragraph and child offsets survive split text, a page edit and a fresh read", async () => {
  const doc = new Doc("📚 Notes");
  const p = doc.line.getParent();
  p.appendText(" end.").setItalic(0, 4, true);
  doc.at(p, 1);
  await doc.insert();
  assert.equal(p.getText(), "📚 Notes (Vale, 2024) end.");
  assert.equal(doc.cursor.getOffset(), "📚 Notes (Vale, 2024)".length);
  const [original] = await citations(doc.adapter());

  // A citation can come back split across two Text children on reload.
  const cut = doc.line.value.indexOf("2024");
  doc.line.deleteText(cut, doc.line.value.length - 1);
  const year = p.appendText("2024)");
  p.appendText(" end.").setItalic(0, 4, true);
  doc.named.clear();
  doc.addNamedRange("ibis_" + original.id, doc.newRange()
    .addElement(doc.line, "📚 Notes ".length, cut - 1).addElement(year).build());
  doc.at(year, 2);
  await assert.rejects(doc.insert(), /caret/);
  doc.at(doc.line, 0);
  await doc.command("revise", { original, field: original.id, index: 0, page: "9" });
  assert.equal(p.getText(), "📚 Notes (Vale, 2024, p. 9) end.");
  assert.equal(doc.line.styles.at(-1).italic, true);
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
  doc.at(doc.line, 1);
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
  const [, heading, ...entries] = doc.body.lines;
  assert.equal(heading.getText(), "References");
  assert.equal(heading.heading, "heading1");
  assert.equal(entries.length, 2);
  assert.ok(entries.every(p => p.start === 36 && p.first === 0));
  assert.ok(entries.some(p => p.text.styles[p.getText().indexOf("Lanterns")]?.italic));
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
  assert.equal(doc.body.lines.length, 4);
  assert.equal((await doc.command("refresh")).written, 0);
  assert.equal(doc.writes, 4);
});

test("Keep preserves the hand-edited named range and Restore replaces only that range", async () => {
  const doc = new Doc();
  await doc.insert();
  const [first] = await citations(doc.adapter());
  doc.line.value = doc.line.value.replace("Vale", "Reed");
  const result = await doc.command("refresh");
  assert.deepEqual(result.kept, [{ id: first.id, reason: "edited" }]);
  assert.equal(doc.line.value, "(Reed, 2024)");
  assert.equal(doc.writes, 1);
  const range = doc.named.get("ibis_" + first.id);
  const [manual] = await citations(doc.adapter());
  await doc.command("keep", { field: first.id, original: manual });
  assert.equal(doc.named.get("ibis_" + first.id), range);
  assert.equal(doc.line.value, "(Reed, 2024)");
  await assert.rejects(doc.command("restore", { field: first.id, original: manual }), { word: "actionCitationChanged" });
  const [kept] = await citations(doc.adapter());
  await doc.command("restore", { field: first.id, original: kept });
  assert.equal(doc.line.value, "(Vale, 2024)");
});

test("a deleted range loses its orphan code, leaving unrelated properties and other tabs alone", async () => {
  const doc = new Doc();
  await doc.insert();
  await doc.command("bibliography");
  const [item] = await citations(doc.adapter());
  doc.named.delete("ibis_" + item.id);
  doc.line.deleteText(0, doc.line.value.length - 1);
  doc.store.setProperty("ibis.other.code.example.0", "other");
  doc.store.setProperty("foreign", "keep");
  await doc.command("refresh");
  assert.equal(doc.named.size, 0);
  assert.equal(doc.body.lines.at(-1).getText(), "");
  assert.equal(Object.keys(doc.store.values).filter(k => k.startsWith("ibis.invented-tab.code.")).length, 0);
  assert.equal(doc.store.values.foreign, "keep");
  assert.equal(doc.store.values["ibis.other.code.example.0"], "other");
});

test("missing properties and a changed document stop the write without replacing text", async () => {
  const doc = new Doc("Map");
  doc.beforeWrite = () => { doc.line.deleteText(0, 2).insertText(0, "Atlas"); };
  let started = false;
  await assert.rejects(run("insert", { key: "vale2024", style: "apa" }, doc.adapter(), ibis, () => {
    started = true;
    return () => { started = false; };
  }), /changed/);
  assert.equal(started, false);
  assert.equal(doc.line.value, "Atlas");
  assert.equal(doc.named.size, 0);
  doc.beforeWrite = null;
  doc.at(doc.line, 5);
  await doc.insert();
  const intact = doc.store.getProperties();
  delete doc.store.values["ibis.invented-tab.ZOTERO_PREF_1"];
  await assert.rejects(doc.command("refresh"), /missing/);
  doc.store.values = intact;
  delete doc.store.values[Object.keys(intact).find(key => key.includes(".code."))];
  await assert.rejects(doc.command("refresh"), /missing/);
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

test("note styles and unknown references leave no placeholder", async () => {
  const doc = new Doc();
  await assert.rejects(doc.command("insert", { key: "vale2024", style: "chicago-notes-bibliography" }), /style-cannot-write/);
  await assert.rejects(doc.insert("missing"));
  assert.equal(doc.writes, 0);
  assert.equal(doc.line.value, "");
});

test("Unicode property pieces reassemble and overflow is refused before any text changes", async () => {
  const doc = new Doc();
  const code = "🌤".repeat(5500);
  const changes = doc.context.changes_(doc.context.context_(), { orphans: [] }, null, [{ id: "large", code }]).changes;
  assert.equal(Object.keys(changes).length, 3);
  doc.store.setProperties(changes);
  assert.equal(Object.values(changes).join(""), code);
  const full = new Doc();
  for (let i = 0; i < 64; i++) full.store.setProperty("other" + i, "x".repeat(8000));
  await assert.rejects(full.insert(), /storage/);
  assert.equal(full.line.value, "");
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
  });
  await assert.rejects(run("insert", { style: "apa", key: "vale2024" }, adapter, ibis,
    () => before.push("begin")), /lost reply/);
  assert.deepEqual(before, ["readDocument", "begin", "applyEdits"]);
});

test("the packaged sidebar forgets expired permission and reconnects only on request", async () => {
  const dir = join(folder, "build");
  execFileSync(process.execPath, [join(import.meta.dirname, "build.mjs"), "en-US", dir], { env: { ...process.env, IBIS: binary }, stdio: "inherit" });
  assert.deepEqual(readdirSync(dir).sort(), ["Code.js", "appsscript.json", "sidebar.html"]);
  const html = readFileSync(join(dir, "sidebar.html"), "utf8");
  const js = html.split('<script type="module">')[1].split("</script>")[0];
  assert.doesNotMatch(js, /(?:^import |^export |node:child_process|\/\* ibis \*\/)/m);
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
  assert.deepEqual(doc.store.values, {});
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
