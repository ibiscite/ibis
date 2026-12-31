// SPDX-License-Identifier: MIT
import "../test-profile.mjs";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { prefPieces, joinPrefs } from "../word/client.mjs";
import { missing, office } from "./needs.mjs";

const runner = fileURLToPath(new URL("writer.mjs", import.meta.url));
const ibis = process.env.IBIS;
assert.ok(ibis, "Run cargo test --locked -p ibis --test all --test writer -- plugins::libreoffice");
const library = `@book{vale2024, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}, publisher = {Imaginary Press}}
@book{fen2023, author = {Fen, Rowan}, title = {Clouds over Invented Hills}, year = {2023}, publisher = {Paper Sky Press}}
`;

test("Word and Writer property pieces hold complete Unicode characters", () => {
  const xml = "界".repeat(254) + "🐦ن";
  const pieces = prefPieces(xml);
  assert.ok(pieces.every(([, value]) => value.length <= 255 && value.isWellFormed()));
  assert.equal(joinPrefs(pieces.reverse()), xml);
});

test("the headless runner prints Writer catalogue errors without starting LibreOffice", async () => {
  const english = await readFile(new URL("../../locales/en-US.ftl", import.meta.url), "utf8");
  const result = spawnSync(process.execPath, [runner, "read"], { encoding: "utf8", windowsHide: true });
  assert.equal(result.status, 1);
  assert.equal(result.stderr.trim(), /^libreoffice-addon-document = (.+)$/m.exec(english)[1]);
});

test("the add-on's own side of a stopped edit", { skip: missing.writer }, () => {
  const result = spawnSync(office.python, [fileURLToPath(new URL("writer_adapter_test.py", import.meta.url))],
    { encoding: "utf8", windowsHide: true, timeout: 120_000 });
  assert.equal(result.status, 0, result.stderr);
});

function citation(field) {
  const match = /^ZOTERO_ITEM CSL_CITATION (\{.*\}) RND[\da-zA-Z]+$/u.exec(field.code);
  assert.ok(match);
  return JSON.parse(match[1]);
}

async function fixture(t) {
  const folder = await mkdtemp(join(tmpdir(), "ibis-writer-test-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const config = join(folder, "ibis-config");
  await mkdir(config);
  await writeFile(join(config, ".ibis-test-profile"), "", { flag: "wx" });
  const bib = join(folder, "invented.bib");
  const draft = join(folder, "invented draft.txt");
  const document = join(folder, "invented draft.odt");
  await writeFile(bib, library);
  // Empty lines between paragraphs are not counted by --at.
  // Writer on Windows reads only CRLF as the end of a paragraph.
  const paragraphs = ["Lanterns on blue shelves.", "Clouds over paper hills.", "One more lantern.", ""];
  await writeFile(draft, paragraphs.join(process.platform === "win32" ? "\r\n\r\n" : "\n\n"));
  const save = (source, format) => execFileSync(office.soffice, [
    `-env:UserInstallation=${pathToFileURL(join(folder, "profile")).href}`,
    "--headless", "--convert-to", format, "--outdir", folder, source,
  ], { windowsHide: true });
  save(draft, "odt:writer8");
  // Changes the document as a person would between two commands.
  const flat = join(folder, "invented draft.fodt");
  const byHand = async (change) => {
    save(document, "fodt");
    await writeFile(flat, change(await readFile(flat, "utf8")));
    save(flat, "odt:writer8");
  };

  const env = { ...process.env, IBIS: ibis, IBIS_CONFIG_DIR: config };
  const args = (command, ...options) => [runner, command, "--document", document, ...options, "--", "--file", bib];
  const writer = (command, ...options) => JSON.parse(execFileSync(process.execPath, args(command, ...options), {
    env, encoding: "utf8", windowsHide: true, timeout: 120_000,
  }));
  return { args, bib, byHand, document, env, flat, save, writer };
}

function insertThree(writer, style, page) {
  // Insert out of order to check Writer's document order and note numbering.
  assert.equal(writer("insert", "--style", style, "--at", "2", "--key", "fen2023").written, 1);
  writer("insert", "--at", "1", "--key", "vale2024");
  writer("insert", "--at", "3", "--key", "vale2024", "--page", page);
}

const clean = { written: 0, kept: [] };

for (const [style, notes] of [["apa", false], ["chicago-notes-bibliography", true]]) {
  test(`headless Writer round trip with ${style}`, { skip: missing.writer }, async (t) => {
    const { args, bib, document, env, writer } = await fixture(t);
    insertThree(writer, style, "7");
    const ids = notes ? ["n1.1", "n2.1", "n3.1"] : ["b1", "b2", "b3"];
    const before = writer("read").fields;
    assert.deepEqual(before.map((field) => field.id), ids);
    assert.equal(citation(before[2]).citationItems[0].locator, "7");
    assert.equal(writer("edit", "--field", ids[2], "--key", "vale2024", "--page", "41").written, 1);
    assert.equal(writer("bibliography").written, 1);

    // Change the bibliography after it exists, then restore its original text.
    await writeFile(bib, library.replace("Clouds over Invented Hills", "Clouds over Paper Hills"));
    assert.ok(writer("edit", "--field", ids[1], "--key", "fen2023").written >= 2);
    assert.match(writer("read").fields.at(-1).text, /Clouds over [Pp]aper [Hh]ills/);
    await writeFile(bib, library);
    writer("edit", "--field", ids[1], "--key", "fen2023");

    assert.deepEqual(writer("refresh"), clean);
    const saved = await readFile(document);
    const refused = spawnSync(process.execPath, args("insert", "--key", "missing"), {
      env, encoding: "utf8", windowsHide: true, timeout: 120_000,
    });
    assert.equal(refused.status, 1);
    assert.match(refused.stderr, /Ibis refused: reference/);
    assert.deepEqual(await readFile(document), saved);

    // Each command closes Writer. Read the ODT in a new process and profile.
    const reopened = writer("read");
    assert.match(reopened.prefs, new RegExp(`/${style}"`));
    assert.match(reopened.prefs, /name="fieldType" value="ReferenceMark"/);
    assert.deepEqual(reopened.fields.map((field) => field.note), notes ? [1, 2, 3, 0] : [0, 0, 0, 0]);
    const [first, second, third, bibliography] = reopened.fields;
    assert.match(first.text, /Vale/);
    assert.match(second.text, /Fen/);
    assert.match(third.text, /\b41\b/);
    const updated = citation(third);
    assert.equal(updated.citationID, citation(before[2]).citationID);
    assert.equal(updated.citationItems[0].locator, "41");
    assert.equal(updated.properties.plainCitation, third.text);
    assert.match(bibliography.code, /^ZOTERO_BIBL \{.*\} CSL_BIBLIOGRAPHY RND[\da-zA-Z]+$/u);
    const entries = bibliography.text.split("\n");
    assert.equal(entries.length, 2);
    assert.match(entries[0], /Clouds over [Ii]nvented [Hh]ills/);
    assert.match(entries[1], /Lanterns of the [Nn]orth/);
  });
}

async function citedText(t) {
  const officeFixture = await fixture(t);
  const { writer } = officeFixture;
  insertThree(writer, "apa", "41");
  assert.equal(writer("bibliography").written, 1);
  return officeFixture;
}

test("headless Writer round trip between in-text citations and notes",
  { skip: missing.writer }, async (t) => {
  const { document, flat, save, writer } = await citedText(t);
  const reopened = writer("read");

  for (const target of ["chicago-notes-bibliography", "apa"]) {
    writer("refresh", "--style", target);
    const moved = writer("read").fields;
    assert.deepEqual(moved.map(f => f.note), target === "apa" ? [0, 0, 0, 0] : [1, 2, 3, 0]);
    assert.deepEqual(moved.slice(0, 3).map(f => citation(f).citationItems),
      reopened.fields.slice(0, 3).map(f => citation(f).citationItems));
    assert.match(moved[3].text, /Clouds/);
    assert.deepEqual(writer("refresh"), clean);
  }

  // A raised number stands right after its word: here, the heading.
  writer("refresh", "--style", "nature");
  writer("insert", "--at", "4", "--key", "vale2024");
  save(document, "fodt");
  assert.match((await readFile(flat, "utf8")).replace(/<[^>]*>/g, ""), /References1(?!\d)/);
});

test("headless Writer round trip keeps neighbouring citations apart",
  { skip: missing.writer }, async (t) => {
  const { byHand, document, flat, save, writer } = await citedText(t);
  const first = writer("read").fields[0];

  // A second citation at the end of a paragraph stays its own field.
  writer("insert", "--at", "1", "--key", "fen2023");
  const [vale, fen] = writer("read").fields;
  assert.equal(vale.text, first.text);
  assert.match(fen.text, /^\(Fen/);

  // Neighbours stay apart both ways, and prose in a note keeps its citation.
  writer("refresh", "--style", "chicago-notes-bibliography");
  await byHand((xml) => {
    assert.match(xml.replace(/<(?!text:note )[^>]*>/g, ""), /shelves\.<text:note /);
    let count = 0;
    return xml.replaceAll(/<text:reference-mark-start [^>]*>/g, (mark) => ++count === 3 ? `See ${mark}` : mark);
  });
  writer("refresh", "--style", "apa");
  const mixed = writer("read").fields;
  assert.deepEqual(mixed.map((field) => field.note), [0, 0, 1, 0, 0]);
  save(document, "fodt");
  const plain = (await readFile(flat, "utf8")).replace(/<[^>]*>/g, "");
  assert.ok(plain.includes(`shelves. ${vale.text} ${fen.text}`));
  assert.ok(plain.includes(`See ${mixed[2].text}`));
  assert.deepEqual(writer("refresh"), clean);
});
