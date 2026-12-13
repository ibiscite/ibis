// SPDX-License-Identifier: MIT
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { libreOffice } from "./writer.mjs";

const office = libreOffice();
const runner = fileURLToPath(new URL("writer.mjs", import.meta.url));
const ibis = process.env.IBIS || fileURLToPath(new URL(process.platform === "win32"
  ? "../../target/debug/ibis.exe" : "../../target/debug/ibis", import.meta.url));
const library = `@book{vale2024, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}, publisher = {Imaginary Press}}
@book{fen2023, author = {Fen, Rowan}, title = {Clouds over Invented Hills}, year = {2023}, publisher = {Paper Sky Press}}
`;

function citation(field) {
  const match = /^ZOTERO_ITEM CSL_CITATION (\{.*\}) RND[\da-zA-Z]+$/u.exec(field.code);
  assert.ok(match);
  return JSON.parse(match[1]);
}

for (const [style, notes] of [["apa", false], ["chicago-notes-bibliography", true]]) {
  test(`headless Writer round trip with ${style}`, { skip: !office && "LibreOffice with bundled Python is absent" }, async (t) => {
    const folder = await mkdtemp(join(tmpdir(), "ibis-writer-test-"));
    t.after(() => rm(folder, { recursive: true, force: true }));
    const config = join(folder, "ibis-config");
    await mkdir(config);
    const bib = join(folder, "invented.bib");
    const draft = join(folder, "invented draft.txt");
    const document = join(folder, "invented draft.odt");
    await writeFile(bib, library);
    // Empty lines between paragraphs are not counted by --at.
    await writeFile(draft, "Lanterns on blue shelves.\n\nClouds over paper hills.\n\nOne more lantern.\n\n");
    execFileSync(office.soffice, [
      `-env:UserInstallation=${pathToFileURL(join(folder, "profile")).href}`,
      "--headless", "--convert-to", "odt:writer8", "--outdir", folder, draft,
    ], { windowsHide: true });

    const env = { ...process.env, IBIS: ibis, IBIS_CONFIG_DIR: config };
    const args = (command, ...options) => [runner, command, "--document", document, ...options, "--", "--file", bib];
    const writer = (command, ...options) => JSON.parse(execFileSync(process.execPath, args(command, ...options), {
      env, encoding: "utf8", windowsHide: true, timeout: 120_000,
    }));

    // Insert out of order to check Writer's document order and note numbering.
    assert.equal(writer("insert", "--style", style, "--at", "2", "--key", "fen2023").written, 1);
    writer("insert", "--at", "1", "--key", "vale2024");
    writer("insert", "--at", "3", "--key", "vale2024", "--page", "7");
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

    const clean = { written: 0, changed: [], kept: [] };
    assert.deepEqual(writer("refresh"), clean);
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

    // A second citation at the end of a paragraph stays its own field.
    if (!notes) {
      writer("insert", "--at", "1", "--key", "fen2023");
      const [vale, fen] = writer("read").fields;
      assert.equal(vale.text, first.text);
      assert.match(fen.text, /^\(Fen/);
    }
  });
}

test("private Writer preserves replies and translates fixed failure codes", {
  skip: process.platform === "win32" && "The fake UNO launcher uses a POSIX shell",
}, async (t) => {
  const root = await mkdtemp(join(tmpdir(), "ibis-writer-errors-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const python = join(root, "python");
  const soffice = join(root, "soffice");
  const document = join(root, "invented draft.odt");
  const fixture = fileURLToPath(new URL("writer.fake-uno.test.py", import.meta.url));
  await writeFile(python, '#!/bin/sh\nexec python3 "$IBIS_TEST_FAKE_UNO" "$@"\n', { mode: 0o700 });
  await writeFile(soffice, "");
  await writeFile(document, "Invented, untouched input");
  const command = async (mode, program, args, input) => {
    const profile = await mkdtemp(join(root, "profile-"));
    try {
      return spawnSync(program, args, {
        env: { ...process.env, LIBREOFFICE_PROGRAM: root, IBIS_TEST_FAKE_UNO: fixture,
          IBIS_FAKE_WRITER_MODE: mode, IBIS: join(profile, "no-ibis"),
          IBIS_TEST_PROFILE: "1", IBIS_CONFIG_DIR: profile, TMPDIR: profile },
        input, encoding: "utf8", timeout: 5000,
      });
    } finally {
      await rm(profile, { recursive: true, force: true });
    }
  };
  const run = (mode, action = "read") =>
    command(mode, process.execPath, [runner, action, "--document", document]);
  const success = await run("ready");
  assert.equal(success.status, 0, success.stderr);
  assert.deepEqual(JSON.parse(success.stdout), { prefs: null, fields: [] });
  for (const [mode, action, expected] of [
    ["open-failed", "read", "Writer couldn’t open the document."],
    ["wrong-document", "read", "The file isn’t a Writer text document."],
    ["read-only", "refresh", "Writer opened the document read-only. Close it in other apps and check permissions."],
    ["start-failed", "read", "The private LibreOffice instance didn’t start."],
    ["unexpected-value", "read", "Writer couldn’t finish this action."],
    ["unexpected-code", "read", "Writer couldn’t finish this action."],
    ["invalid-reply", "read", "Writer automation sent an invalid reply."],
    ["no-reply", "read", "Writer automation ended without a reply."],
    ["closed-uncleanly", "read", "Writer automation couldn’t close cleanly."],
  ]) {
    const refused = await run(mode, action);
    assert.equal(refused.status, 1, `${mode}: ${refused.error ?? refused.stderr}`);
    assert.equal(refused.stdout, "", mode);
    assert.equal(refused.stderr.trim(), expected, mode);
  }
  const wire = await command("ready", python, [fileURLToPath(new URL("writer.py", import.meta.url))],
    [JSON.stringify({ action: "open", url: pathToFileURL(document).href, soffice, at: 2, readOnly: false }),
      JSON.stringify({ action: "placeholder", name: "invented", bibliography: false, footnote: false }), ""].join("\n"));
  assert.equal(wire.status, 1, wire.stderr);
  assert.deepEqual(wire.stdout.trim().split("\n").map(JSON.parse), [{ result: null }, { error: "no-paragraph" }]);
  assert.equal(await readFile(document, "utf8"), "Invented, untouched input");
});
