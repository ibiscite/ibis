// SPDX-License-Identifier: MIT
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { mountPane } from "./taskpane.mjs";
import { insertCitation, readTransfer } from "./word.mjs";

const require = createRequire(new URL("../../apps/desktop/package.json", import.meta.url));
const { JSDOM } = require("jsdom");
const exec = promisify(execFile);
const here = fileURLToPath(new URL(".", import.meta.url));
const WORD = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const DATA = "urn:ibiscite:word-citations:1";
const PKG = "http://schemas.microsoft.com/office/2006/xmlPackage";
const TAG = "ibis:cite:first";
const BIB = "ibis:bibliography";
const reference = "a".repeat(64);
const state = { style: "apa", citations: { first: { reference } }, references: { [reference]: {} } };

function sample() {
  const control = (id, tag, content) => '<w:sdt><w:sdtPr><w:id w:val="' + id
    + '"/><w:tag w:val="' + tag + '"/></w:sdtPr><w:sdtContent>' + content + '</w:sdtContent></w:sdt>';
  return {
    version: 1,
    body: '<w:body xmlns:w="' + WORD + '"><w:p>'
      + control(1, TAG, "<w:r><w:t>(Vale, 2024, p. 7)</w:t></w:r>") + "</w:p>"
      + control(2, BIB, "<w:p><w:r><w:t>Invented atlas</w:t></w:r></w:p>") + "</w:body>",
    data: '<citations xmlns="' + DATA + '" json="' + JSON.stringify(state).replaceAll('"', "&quot;") + '"/>',
  };
}

function wordHost(dom, options = {}) {
  const result = { data: [], markup: null, writes: 0, tags: options.tags ?? [] };
  const collection = (tag) => ({
    load() {},
    get items() { return result.tags.filter((existing) => !tag || existing === tag); },
    getByTag: collection,
  });
  const document = {
    body: { text: options.text ?? "\r", load() {} },
    contentControls: collection(),
    customXmlParts: {
      getByNamespace(namespace) {
        assert.equal(namespace, DATA);
        return { getCount: () => ({ value: result.data.length }) };
      },
      add(data) {
        result.data.push(data);
        return { delete() { result.data.splice(result.data.indexOf(data), 1); } };
      },
    },
    getSelection() {
      return {
        isEmpty: options.collapsed ?? true,
        parentBody: { type: options.location ?? "MainDoc", load() {} },
        load() {},
        insertOoxml(xml, where) {
          assert.equal(where, "Replace");
          result.writes++;
          result.markup = xml;
          const decoded = new dom.DOMParser().parseFromString(xml, "text/xml");
          const controls = decoded.getElementsByTagNameNS(WORD, "tag");
          result.tags = Array.from(controls, (control) => control.getAttributeNS(WORD, "val"));
          if (options.stripControl) result.tags.pop();
          return { delete() { result.markup = null; result.tags = []; } };
        },
      };
    },
  };
  return { result, api: { run: (fn) => fn({ document, sync: async () => {} }) } };
}

test("the task-pane submit calls Word with the formatted controls and portable metadata", async () => {
  const dom = new JSDOM(await readFile(join(here, "taskpane.html"), "utf8")).window;
  const host = wordHost(dom);
  const raw = JSON.stringify(sample());
  const file = dom.document.getElementById("citation");
  Object.defineProperty(file, "files", {value: [{ size: raw.length, text: async () => raw }]});
  const office = { HostType: { Word: "Word" }, context: { requirements: { isSetSupported: () => true } } };
  mountPane(dom.document, office, host.api, "Word");
  // jsdom does not support filling a native file input. The selected file
  // above is supplied to the real submit handler.
  dom.document.querySelector("form").noValidate = true;

  const done = new Promise((resolve) => {
    const output = dom.document.querySelector("output");
    const observer = new dom.MutationObserver(() => {
      observer.disconnect();
      resolve(output.textContent);
    });
    observer.observe(output, { childList: true });
  });
  dom.document.querySelector("button").click();
  assert.equal(await done, "Citation and bibliography inserted.");
  assert.deepEqual(host.result.tags, [TAG, BIB]);
  assert.equal(host.result.data.length, 1);
  assert.match(host.result.markup, /\/relationships\/officeDocument"/);
  assert.match(host.result.markup, /\(Vale, 2024, p\. 7\)/);
  await assert.rejects(insertCitation(host.api, readTransfer(raw, dom)), /blank disposable/);
  assert.equal(host.result.writes, 1);
});

test("refuses nonblank and non-caret selections, malformed parts and unsafe Word markup", async () => {
  const dom = new JSDOM().window;
  const transfer = readTransfer(JSON.stringify(sample()), dom);
  for (const options of [{ text: "Existing prose" }, { collapsed: false }, { location: "Header" }, { tags: [TAG] }]) {
    const host = wordHost(dom, options);
    await assert.rejects(insertCitation(host.api, transfer), /blank disposable/);
    assert.equal(host.result.writes, 0);
  }
  for (const file of [
    { ...sample(), body: sample().body.replace("<w:t>", "<w:instrText>").replace("</w:t>", "</w:instrText>") },
    { ...sample(), body: "<!DOCTYPE x>" + sample().body },
    { ...sample(), data: sample().data.replace(reference, "b".repeat(64)) },
  ]) {
    assert.throws(() => readTransfer(JSON.stringify(file), dom), /citation file/);
  }
});

test("removes the insertion if Word drops a content control", async () => {
  const dom = new JSDOM().window;
  const host = wordHost(dom, { stripControl: true });
  await assert.rejects(insertCitation(host.api, readTransfer(JSON.stringify(sample()), dom)), /could not finish/);
  assert.equal(host.result.markup, null);
  assert.deepEqual(host.result.data, []);
});

const python = process.env.IBIS_WORD_TEST_PYTHON ?? "python3";
const binary = process.env.IBIS_WORD_TEST_BIN;

// Rebuild a DOCX from the captured calls, with the same main part and custom
// XML relationship shape as the Rust seed. Native Word is checked separately.
const capturedDocx = `
import json, sys
from zipfile import ZipFile
from prepare import write_seed, REL, DOCUMENT_REL
capture, filename = sys.argv[1:]
with open(capture, encoding="utf-8") as source:
    data = json.load(source)
write_seed(filename)
with ZipFile(filename) as seed:
    original = {name: seed.read(name) for name in ("_rels/.rels", "[Content_Types].xml")}
with ZipFile(filename, "w") as docx:
    for name, contents in original.items():
        docx.writestr(name, contents)
    docx.writestr("word/document.xml", data["document"])
    docx.writestr("word/_rels/document.xml.rels", '<Relationships xmlns="' + REL + '"><Relationship Id="rId1" Type="' + DOCUMENT_REL + '/customXml" Target="../customXml/ibis-word.xml"/></Relationships>')
    docx.writestr("customXml/ibis-word.xml", data["metadata"])
`;

async function startZotero() {
  const record = {
    key: "SYNTH001",
    version: 1,
    data: { key: "SYNTH001", version: 1, itemType: "book", title: "Invented atlas",
      citationKey: "Vale2024", date: "2024", publisher: "Imaginary Press",
      dateModified: "2026-11-15T12:00:00Z",
      creators: [{ creatorType: "author", firstName: "Avery", lastName: "Vale" }] },
  };
  const server = createServer((request, response) => {
    const orders = request.url.includes("format=versions") ? { SYNTH001: 1 } : [record];
    const body = JSON.stringify(orders);
    response.writeHead(200, {
      "Content-Type": "application/json",
      "Content-Length": Buffer.byteLength(body),
      "Zotero-API-Version": "3",
      "X-Zotero-Version": "10.0.6",
      "Zotero-Server-ID": "invented-word-command",
      "Last-Modified-Version": "1",
      "Total-Results": "1",
    });
    response.end(body);
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  return server;
}

test("both real Ibis source paths survive a captured task-pane insertion and a source-free edit", { skip: !binary }, async (t) => {
  const dom = new JSDOM().window;
  const root = await realpath(await mkdtemp(join(tmpdir(), "ibis-word-command-")));
  t.after(() => rm(root, { recursive: true, force: true }));
  const server = await startZotero();
  t.after(() => { if (server.listening) server.close(); });
  const bib = join(root, "refs.bib");
  await writeFile(bib, "@book{Vale2024, author={Vale, Avery}, year={2024}, title={Invented atlas}, publisher={Imaginary Press}}\n");
  const inputs = [
    ["bibtex", ["--file", bib]],
    ["zotero", ["--zotero-port", String(server.address().port)]],
  ];
  for (const [label, source] of inputs) {
    const file = join(root, label + ".json");
    await exec(python, ["-B", "prepare.py", "--ibis", binary, ...source, "--key", "Vale2024", "--page", "7", file], {
      cwd: here, env: { ...process.env, IBIS_CONFIG_DIR: join(root, label + "-author") },
    });
  }
  await rm(bib);
  await new Promise((resolve) => server.close(resolve));

  for (const [label] of inputs) {
    const file = join(root, label + ".json");
    const host = wordHost(dom);
    await insertCitation(host.api, readTransfer(await readFile(file, "utf8"), dom));
    const flat = new dom.DOMParser().parseFromString(host.result.markup, "text/xml");
    assert.equal(flat.getElementsByTagNameNS(PKG, "part").length, 2);
    assert.deepEqual(host.result.tags, [TAG, BIB]);
    assert.equal(host.result.data.length, 1);

    const capture = join(root, label + "-capture.json");
    const inserted = join(root, label + "-inserted.docx");
    const refreshed = join(root, label + "-refreshed.docx");
    const edited = join(root, label + "-edited.docx");
    const document = new dom.XMLSerializer().serializeToString(flat.getElementsByTagNameNS(WORD, "document")[0]);
    assert.match(document, /\(Vale, 2024, p\. 7\)/);
    assert.match(document, /Invented atlas/);
    await writeFile(capture, JSON.stringify({
      document: document.replace("Invented atlas", "Deliberately stale title"),
      metadata: host.result.data[0],
    }));
    await exec(python, ["-B", "-c", capturedDocx, capture, inserted], { cwd: here });
    const env = { ...process.env, IBIS_CONFIG_DIR: join(root, label + "-recipient") };
    const refresh = await exec(binary, ["__word", inserted, refreshed, '{"action":"refresh"}'], { env });
    assert.deepEqual(JSON.parse(refresh.stdout), {
      changed_occurrences: [], references: 1, citations: [["first", { term: "page", value: "7" }]],
    });
    const edit = await exec(binary, ["__word", refreshed, edited,
      '{"action":"edit","occurrence":"first","locator":{"term":"page","value":"41"}}'], { env });
    assert.deepEqual(JSON.parse(edit.stdout), {
      changed_occurrences: ["first"], references: 1, citations: [["first", { term: "page", value: "41" }]],
    });
    const compareBodies = `
import json, sys
from xml.etree.ElementTree import canonicalize
from zipfile import ZipFile
with open(sys.argv[1], encoding="utf-8") as source:
    expected = canonicalize(json.load(source)["document"].replace("Deliberately stale title", "Invented atlas"))
with ZipFile(sys.argv[2]) as refreshed, ZipFile(sys.argv[3]) as edited:
    assert canonicalize(refreshed.read("word/document.xml")) == expected
    assert canonicalize(edited.read("word/document.xml")) == expected.replace("p. 7", "p. 41")
`;
    await exec(python, ["-B", "-c", compareBodies, capture, refreshed, edited]);
    t.diagnostic(label + " inserted two controls, repaired a stale bibliography, and changed page 7 to 41 without the source");
  }
});
