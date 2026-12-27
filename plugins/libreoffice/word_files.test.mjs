// SPDX-License-Identifier: MIT
// Citations stay live from Writer to Word and back: the real add-on in a
// headless Writer opens, changes and saves the documents of
// fixtures/zotero/word, which Zotero and Ibis wrote in Word.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { libreOffice } from "./writer.mjs";

const office = libreOffice();
const windows = process.platform === "win32";
const unopkg = office && join(dirname(office.soffice), windows ? "unopkg.com" : "unopkg");
const skip = !office ? "LibreOffice with Python UNO is absent"
  : !existsSync(unopkg) ? "LibreOffice's extension tool is absent"
    : ![dirname(office.soffice), "/usr/lib/libreoffice/program"].some((folder) => existsSync(join(folder, "pythonscript.py"))) ? "LibreOffice has no Python scripting"
      : !windows && process.getuid() === 0 ? "LibreOffice's extension tool refuses root" : false;
// One test for each document, so plugins.rs can run them side by side.
for (const name of ["apa", "notes", "ibis-apa", "ibis-notes"]) test(`citations stay live between Word files and Writer: ${name}`, { skip, timeout: 600_000 }, async (t) => {
  const folder = await mkdtemp(join(tmpdir(), "ibis-word-files-"));
  t.after(() => rm(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  const env = { ...process.env, IBIS_CONFIG_DIR: join(folder, "config"), IBIS_TEST_PROFILE: "1" };
  await mkdir(env.IBIS_CONFIG_DIR);
  await writeFile(join(env.IBIS_CONFIG_DIR, ".ibis-test-profile"), "", { flag: "wx" });
  // `setup` builds the add-on and hands it to LibreOffice, here to a program that ignores it.
  execFileSync(process.env.IBIS, ["libreoffice", "setup"], {
    env: { ...env, IBIS_LIBREOFFICE_PROGRAM: windows ? join(process.env.SystemRoot, "System32", "where.exe") : "/bin/true" },
  });
  const oxt = (await readdir(join(folder, "config"), { recursive: true })).find((name) => name.endsWith("ibis.oxt"));
  const profile = pathToFileURL(join(folder, "profile")).href;
  execFileSync(unopkg, ["add", `-env:UserInstallation=${profile}`, join(folder, "config", oxt)], { env, stdio: "ignore" });
  const written = JSON.parse(await readFile(new URL(`../../fixtures/zotero/word/${name}.json`, import.meta.url), "utf8"));
  const said = JSON.parse(execFileSync(office.python, [fileURLToPath(new URL("word_files.py", import.meta.url))], {
    env, encoding: "utf8", windowsHide: true, maxBuffer: 1 << 26,
    input: JSON.stringify({ folder, profile, soffice: office.soffice, documents: { [name]: written } }),
  }));
  if (process.env.IBIS_TEST_TRACE) console.error(JSON.stringify(said, null, 1));

  const step = (what) => said[`${name} ${what}`];
  const wrote = written.fields.map(({ code, text }) => ({ code: code.trim(), text: text.replace(/\r$/, "").replaceAll("\r", "\n") }));
  const bare = (fields) => fields.map(({ code, text }) => ({ code: code.trim().replace(/^ADDIN /, "").replace(/ RND\w+$/, ""), text }));
  const live = (held, what) => assert.deepEqual(bare(held.marks), bare(wrote), `${name} ${what}`);

  // Opening changes nothing a person could see, save or undo.
  live(step("opened"), "opened");
  assert.ok(step("opened").marks.every(({ code }) => / RND\w+$/.test(code)));
  assert.deepEqual([step("opened").modified, step("opened").undo, step("opened").type], [false, [], ["ReferenceMark"]]);
  // Ibis is done once Writer tells others of the view. A change after that shows on a slow computer.
  const later = step("opening").slice(step("opening").indexOf("OnViewCreated"));
  assert.ok(later.includes("OnLayoutFinished"));
  assert.ok(!later.includes("OnModifyChanged"), `${name} counted as changed after it opened`);
  live(step("undone"), "after a deletion is undone");

  // The Word file has Word's fields with the codes Word gave, and the open document is as it was.
  const word = (saved, what) => {
    const order = ({ code }) => wrote.findIndex((field) => field.code === code);
    assert.deepEqual(saved.fields.map(({ code, text }) => ({ code, text })).sort((a, b) => order(a) - order(b)), wrote, `${name} ${what}`);
    for (const { text, italic, note } of saved.fields) {
      assert.equal(italic, text.split("\n").map((line) => line[0]).join(""), `${name} ${what}: formatting`);
      assert.equal(note, Boolean(written.fields.find((field) => field.text.startsWith(text))?.note));
    }
    assert.deepEqual(saved.type.flat().filter(Boolean), ["Field"]);
  };
  word(step("saved"), "saved");
  const [before, after] = step("kept");
  assert.deepEqual(after, { ...before, modified: false }, `${name}: saving changed the open document`);

  // Through ODT and back, which is where citations used to become text.
  word(step("from odt"), "saved from ODT");
  live(step("still open"), "after saving from ODT");
  live(step("odt opened"), "in ODT");
  const [aside, afterwards] = step("side by side");
  assert.deepEqual(afterwards, { ...aside, modified: false }, `${name}: saving changed neighbouring citations`);
  const sides = step("side by side file").fields.filter(({ code }) => /"(left|right)"/.test(code));
  assert.deepEqual(sides.map(({ text, changed }) => [text, ...changed]), [["(e!ft)", "!", "l"], ["(right)", "(right)", ""]]);
  assert.deepEqual([step("hanging"), step("tracked")], [[1270, -1270], true]);
  live(step(".rtf"), "through RTF");
  assert.deepEqual(step(".rtf").type, ["ReferenceMark"]);
  // An old .doc cannot hold them; it must still have their text.
  assert.equal(step(".doc").marks.length, 0);
  assert.equal(step(".doc").text, step("still open").text);

  // A bibliography over several pages; Writer crashed when its section went after its text.
  const [pages, listed, ...stored] = step("long");
  assert.ok(pages > 1);
  for (const held of stored) assert.deepEqual(held, { ...listed, modified: false }, `${name}: saving changed a long bibliography`);
  const entries = (fields) => fields.find(({ code }) => code.includes("ZOTERO_BIBL")).text;
  assert.equal(entries(step("long file").fields), entries(listed.marks));
  if (name.startsWith("ibis-")) {
    const [longer, shorter, left, undone] = step("long refreshed");
    assert.ok(left < pages && shorter.marks.length === longer.marks.length);
    assert.deepEqual([undone.marks, undone.text], [longer.marks, longer.text], `${name}: Undo of a refresh`);
  }

  const byCode = (a, b) => (a.code < b.code ? -1 : 1);
  assert.equal(step("refreshed").marks.length, wrote.length);
  assert.equal(step("refreshed").undo.length <= 1, true);
  assert.deepEqual(bare(step("refreshed file").fields).sort(byCode), bare(step("refreshed").marks).sort(byCode));

  const grown = step("grown").fields.filter(({ code }) => /"over/.test(code));
  assert.deepEqual(grown.map(({ text }) => text), ["(first) ", "(second)"]);

  const [linked, kept] = step("linked");
  assert.deepEqual(kept, { ...linked, modified: false }, `${name}: saving changed a deleted citation`);
  const [reopened, links, deleted] = step("linked opened");
  assert.ok(reopened.marks.some(({ code }) => /"linked"/.test(code)), "a citation whose deletion is tracked stays live");
  assert.deepEqual([links, deleted], [["https://example.org/invented"], true]);

  const [told, still, ...files] = step("comments");
  assert.deepEqual(still, told, `${name}: saving changed the comments`);
  const about = Object.fromEntries(files[0]);
  assert.deepEqual([about["Which edition?"], about["Page?"]], ["(seen here)", ""], "a comment on a citation stays");
  assert.match(about["This claim?"], /^\S.*\(seen here\)$/);
  assert.deepEqual(files[1], files[0], `${name}: comments change with every save`);
  assert.ok(step("comments file").fields.some(({ code }) => /"discussed"/.test(code)));

  const pasted = step("pasted");
  assert.match(pasted.marks.at(-1).code, /^ZOTERO_ITEM .*"pasted"/);
  assert.equal(pasted.undo.length, 2);
  assert.deepEqual(step("other fields"), ["", ""], "a field that is not a citation stays");
  assert.deepEqual(step("other fields again").map((code) => /"pasted"/.test(code)), [false, true, false]);
  assert.doesNotMatch(step("unpasted"), /Typed\./);
  assert.deepEqual(step("emptied").fields, []);
  assert.deepEqual(step("emptied").type.flat().filter(Boolean), ["Field"]);

  // Only this document takes those steps.
  if (name !== "ibis-notes") return;
  const [unsaved, plain, clean, fields] = said["saved again"];
  assert.deepEqual([unsaved, plain], [true, []], "a file with plain citations counted as saved");
  assert.equal(clean, false);
  assert.deepEqual(bare(fields).sort(byCode), bare(wrote).sort(byCode));
  // Whether the window was held and changes were tracked: in both steps of a change that fails, then after it.
  const during = [true, false];
  assert.deepEqual(said.waits, [[during, during, [false, true], during, during, [true, true], [false, true]], true, true, null, false]);
});
