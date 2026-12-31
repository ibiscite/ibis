// SPDX-License-Identifier: MIT
// The Ibis add-on in a real, visible Writer: Settings' setup hands LibreOffice
// the add-on, the picker's citation goes into the open document as a live
// citation, the Ibis menu adds a bibliography and refreshes, and Edit › Undo
// takes a whole command back. Needs LibreOffice with Python scripting, a
// display (run under xvfb-run on Linux) and a user other than root, since
// LibreOffice's extension tool refuses root.
import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmod, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { tmpdir, userInfo } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";

const soffice = ["/usr/bin/soffice", "/usr/lib/libreoffice/program/soffice",
  "/Applications/LibreOffice.app/Contents/MacOS/soffice"].find(existsSync);
const unopkg = soffice && ["/usr/bin/unopkg", soffice.replace(/soffice$/, "unopkg")].find(existsSync);
const ibis = process.env.IBIS;
const scripting = ["/usr/lib/libreoffice/program/pythonscript.py",
  "/Applications/LibreOffice.app/Contents/Resources/pythonscript.py"].some(existsSync);
const skip = !soffice || !unopkg ? "LibreOffice is absent"
  : !scripting ? "LibreOffice has no Python scripting"
    : process.platform === "win32" ? "the Windows check runs on a Windows machine"
      : process.platform === "linux" && !process.env.DISPLAY ? "no display: run under xvfb-run"
        : userInfo().uid === 0 ? "LibreOffice's extension tool refuses root"
          : !ibis ? "run the plugins::libreoffice_addon Cargo test or set IBIS" : false;

const library = `@book{vale2024, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}, publisher = {Imaginary Press}}
@book{fen2023, author = {Fen, Rowan}, title = {Clouds over Invented Hills}, year = {2023}, publisher = {Paper Sky Press}}
`;

const wait = (ms) => new Promise((done) => setTimeout(done, ms));

async function until(check, what, seconds = 60) {
  if (process.env.IBIS_TEST_TRACE) console.error(`waiting for ${what}`);
  for (let left = seconds * 4; left > 0; left -= 1) {
    const value = await check();
    if (value) return value;
    await wait(250);
  }
  throw new Error(`${what} did not happen in ${seconds} s`);
}

test("the Ibis add-on puts live citations into the open Writer document", { skip, timeout: 300_000 }, async (t) => {
  const folder = await mkdtemp(join(tmpdir(), "ibis-addon-test-"));
  const office = { child: null };
  t.after(async () => {
    // `soffice` only waits for LibreOffice, which would write its profile again.
    const family = (pid) => [pid, ...spawnSync("pgrep", ["-P", pid], { encoding: "utf8" }).stdout.split("\n").filter(Boolean).flatMap(family)];
    for (const pid of office.child?.exitCode === null && !office.child.signalCode ? family(String(office.child.pid)) : []) {
      try { process.kill(Number(pid), "SIGKILL"); } catch { /* It has ended. */ }
    }
    await rm(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  });
  const profile = join(folder, "office");
  const config = join(folder, "ibis");
  const runtime = join(folder, "run");
  await mkdir(runtime, { mode: 0o700 });
  const bib = join(folder, "invented.bib");
  await writeFile(bib, library);
  const settings = join(config, process.platform === "darwin" ? "com.ibiscite.ibis.native" : "com.ibiscite.ibis.nightly");
  await mkdir(settings, { recursive: true });
  await writeFile(join(config, ".ibis-test-profile"), "", { flag: "wx" });
  await writeFile(join(settings, "settings.json"), JSON.stringify({ schema_version: 2, library: { bibtex: bib } }));
  // LibreOffice for this test only: its own profile, through a wrapper Ibis runs.
  const installation = `-env:UserInstallation=${pathToFileURL(profile).href}`;
  const program = join(folder, "soffice");
  await writeFile(program, `#!/bin/sh\nexec "${soffice}" "${installation}" "$@"\n`);
  await chmod(program, 0o755);
  const env = {
    ...process.env, HOME: folder, IBIS_TEST_PROBE: join(folder, "probe.json"), IBIS_CONFIG_DIR: config, XDG_RUNTIME_DIR: runtime,
    IBIS_TEST_PROFILE: "1", IBIS_LIBREOFFICE_PROGRAM: program, IBIS_LIBREOFFICE_PROFILE: join(profile, "user"), USER: userInfo().username,
  };
  // The picker sends the resolved reference, including the CSL snapshot.
  const found = (query) => {
    const { id, csl } = JSON.parse(execFileSync(ibis, ["--json", "search", query], { env, encoding: "utf8" }))
      .data.hits[0].item.object.data;
    const identity = "urn:ibis:" + createHash("sha256").update(JSON.stringify(id)).digest("hex");
    return { identity, item_data: JSON.stringify({ ...csl, id: identity }) };
  };
  const status = () => JSON.parse(execFileSync(ibis, ["--json", "libreoffice", "status"], { env, encoding: "utf8" })).data;
  assert.equal(status().state, "needed");

  // Settings' setup writes the add-on and hands it to LibreOffice, which asks
  // the person; here its extension tool stands in for that yes.
  const recorder = join(folder, "record");
  await writeFile(recorder, `#!/bin/sh\necho "$@" > "${join(folder, "handed")}"\n`);
  await chmod(recorder, 0o755);
  execFileSync(ibis, ["libreoffice", "setup"], { env: { ...env, IBIS_LIBREOFFICE_PROGRAM: recorder } });
  const oxt = join(settings, "ibis.oxt");
  assert.equal((await until(() => readFile(join(folder, "handed"), "utf8").catch(() => ""), "setup")).trim(), oxt);
  execFileSync(unopkg, ["add", installation, oxt], { env, stdio: "ignore" });
  assert.equal(status().state, "ready");

  const draft = join(folder, "invented draft.txt");
  await writeFile(draft, "Lanterns on blue shelves.\n");
  execFileSync(soffice, [installation, "--headless", "--convert-to", "odt:writer8", "--outdir", folder, draft], { env });
  const document = join(folder, "invented draft.odt");
  // A probe of the test's own, installed beside the add-on, reports what the
  // open window holds and presses Undo.
  const probe = join(folder, "probe.json");
  await installProbe(folder, installation, env);
  office.child = spawn(soffice, [installation, "--norestore", "--nologo", document], { env, stdio: "ignore" });

  const script = (oxt, fn) => execFileSync(program,
    [`vnd.sun.star.script:${oxt}|python|${oxt.replace(".oxt", ".py")}$${fn}?language=Python&location=user:uno_packages`],
    { env, timeout: 30_000 });
  const look = async (fn = "probe") => {
    await rm(probe, { force: true });
    script("probe.oxt", fn);
    return JSON.parse(await until(() => readFile(probe, "utf8").catch(() => ""), "the probe"));
  };
  // The profile lock appears before Writer opens the document. Wait for
  // the draft's own lock before handing a script URL to the running instance.
  await until(() => existsSync(join(folder, ".~lock.invented draft.odt#")), "Writer opening the draft", 90);
  const draftBeforeCitation = await look();
  assert.equal(draftBeforeCitation.text.trim(), "Lanterns on blue shelves.");

  // The person types on at the end of the text, where the citation goes.
  script("probe.oxt", "end");
  // The picker leaves the citation it chose, then LibreOffice runs `insert`.
  // In Ibis's own settings folder, readable by this person only.
  await mkdir(join(settings, "libreoffice"), { mode: 0o700 });
  let serial = 0;
  const token = () => String(serial).padStart(32, "0");
  const request = () => join(settings, "libreoffice", `${token()}.json`);
  const insert = (citationToken = token()) => {
    const now = Date.now();
    script("ibis.oxt", `insert(${citationToken},${now},${now},1)`);
  };
  const arrived = async () => {
    const receipt = await until(async () => {
      const text = await readFile(request(), "utf8").catch((error) => {
        if (error.code === "ENOENT") return "";
        throw error;
      });
      return text && !Object.hasOwn(JSON.parse(text), "citation") && text;
    }, "Writer's receipt");
    assert.equal(JSON.parse(receipt), "Arrived");
  };
  const send = async (reference, style = "apa") => {
    serial += 1;
    const pending = JSON.stringify({
      token: token(),
      until_ms: Date.now() + 4900,
      citation: { style, references: [reference] },
    });
    await writeFile(request(), pending, { mode: 0o600, flag: "wx" });
    return pending;
  };
  const vale = found("Lanterns");
  await send({ ...vale, locator: { term: "page", value: "7" } });
  insert();
  await arrived();
  const cited = await until(async () => {
    const now = await look();
    return now.marks.length === 1 && now;
  }, "the citation");
  assert.match(cited.marks[0].name, /^ZOTERO_ITEM CSL_CITATION \{.*\} RND\w+$/);
  assert.equal(cited.marks[0].text, "(Vale, 2024, p. 7)");
  assert.ok(cited.prefs > 0, "the document's style was saved");
  assert.equal(cited.text.trim(), "Lanterns on blue shelves. (Vale, 2024, p. 7)");
  // Replaying a completed insert leaves both its receipt and the document intact.
  insert();
  assert.deepEqual(await look(), cited);
  assert.equal(JSON.parse(await readFile(request(), "utf8")), "Arrived");
  // Edit › Undo names the step as the Ibis menu does.
  assert.equal(cited.steps[0], "Add Citation");
  script("probe.oxt", "undo");
  assert.deepEqual(await look(), draftBeforeCitation, "one Undo restores both the text and document style");
  script("probe.oxt", "redo");
  assert.deepEqual(await look(), cited, "one Redo restores both the text and document style");

  // The Ibis menu's Add Bibliography, then Refresh after the library changed.
  script("ibis.oxt", "add_bibliography");
  const listed = await until(async () => {
    const now = await look();
    return now.sections.length === 1 && now;
  }, "the bibliography");
  assert.match(listed.sections[0].text, /Vale, A\. \(2024\)\. Lanterns of the North/);
  // As in Word: its own heading, and each entry's later lines hang.
  assert.deepEqual(listed.headings, ["References"]);
  assert.deepEqual(listed.indents, [[1270, -1270]]);
  assert.equal(listed.steps[0], "Add Bibliography");
  assert.deepEqual(await look("cite_in_bibliography"), { error: "selection" });
  assert.deepEqual(await look(), listed);
  // A second citation updates the bibliography in the same step.
  script("probe.oxt", "start");
  const late = token();
  const pending = await send(found("Clouds"));
  insert(late);
  assert.deepEqual(await look(), listed);
  assert.equal(await readFile(request(), "utf8"), pending);
  insert();
  await arrived();
  const both = await until(async () => {
    const now = await look();
    return now.marks.length === 2 && /Clouds/.test(now.sections[0]?.text ?? "") && now;
  }, "the second citation");
  assert.match(both.text, /^\(Fen, 2023\)Lanterns/);
  assert.match(both.sections[0].text, /^Fen, R\. \(2023\)\. Clouds over Invented Hills/);
  assert.deepEqual(both.indents, [[1270, -1270], [1270, -1270]]);

  // Refresh finds everything current and changes nothing.
  script("ibis.oxt", "refresh");
  assert.deepEqual(await look(), both);

  // Edit › Undo takes back the whole second citation, bibliography included,
  // then the whole bibliography.
  script("probe.oxt", "undo");
  await until(async () => (await look()).marks.length === 1, "undoing the second citation");
  assert.doesNotMatch((await look()).sections[0].text, /Clouds/);
  script("probe.oxt", "undo");
  await until(async () => (await look()).sections.length === 0, "undoing the bibliography");
  const undone = await look();
  assert.equal(undone.marks[0].text, "(Vale, 2024, p. 7)");
  assert.deepEqual(undone.headings, [], "the heading went with the bibliography");

  script("probe.oxt", "edit_citation");
  const edited = await look();
  assert.equal(edited.marks[0].text, "(Vale manually corrected, 2024, p. 7)");
  const data = { ...JSON.parse(vale.item_data), title: "Lanterns of the North, revised" };
  script("probe.oxt", "start");
  await send({ ...vale, item_data: JSON.stringify(data) });
  insert();
  await arrived();
  const revised = await until(async () => {
    const now = await look();
    return now.marks.find((mark) => mark.text === edited.marks[0].text && mark.name.includes(data.title)) && now;
  }, "the metadata update in the manually edited citation");
  assert.equal(revised.marks.length, 2);
  script("probe.oxt", "undo");
  assert.deepEqual(await look(), edited);
  script("probe.oxt", "undo"); // Undo the manual correction.
  script("probe.oxt", "undo");
  const original = await look();
  assert.equal(original.prefs, 0);
  assert.equal(original.marks.length, 0);

  // Typing continues in the note. The bibliography still belongs in the body.
  script("probe.oxt", "end");
  await send({ ...found("Lanterns"), locator: { term: "page", value: "41" } }, "chicago-notes-bibliography");
  insert();
  await arrived();
  const noted = await look();
  assert.match(noted.marks[0].text, /41/);
  assert.doesNotMatch(noted.text, /Vale/);
  script("ibis.oxt", "add_bibliography");
  assert.match((await look()).text, /Lanterns of the North/);
});

/** A test-only extension with `probe` and `undo` scripts. */
async function installProbe(folder, installation, env) {
  const root = join(folder, "probe");
  await mkdir(join(root, "META-INF"), { recursive: true });
  await mkdir(join(root, "python"));
  await writeFile(join(root, "META-INF", "manifest.xml"), `<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="http://openoffice.org/2001/manifest">
  <manifest:file-entry manifest:full-path="python" manifest:media-type="application/vnd.sun.star.framework-script"/>
</manifest:manifest>
`);
  await writeFile(join(root, "description.xml"), `<?xml version="1.0" encoding="UTF-8"?>
<description xmlns="http://openoffice.org/extensions/description/2006"><identifier value="org.ibiscite.probe"/><version value="1"/></description>
`);
  await writeFile(join(root, "python", "probe.py"), `import json, os

def document():
    """The one document open: no window manager gives a window the focus."""
    return XSCRIPTCONTEXT.getDesktop().getComponents().createEnumeration().nextElement()

def probe(*_):
    doc = document()
    marks = doc.getReferenceMarks()
    sections = doc.getTextSections()
    props = doc.getDocumentProperties().getUserDefinedProperties().getPropertySetInfo().getProperties()
    out = {
        "text": doc.getText().getString(),
        "marks": [{"name": n, "text": marks.getByName(n).getAnchor().getString()} for n in marks.getElementNames()],
        "sections": [{"name": n, "text": sections.getByName(n).getAnchor().getString()}
                     for n in sections.getElementNames() if n.startswith("ZOTERO_BIBL")],
        "prefs": len([p for p in props if p.Name.startswith("ZOTERO_PREF_")]),
        "headings": [],
        "indents": [],
        "steps": list(doc.getUndoManager().getAllUndoActionTitles()),
    }
    paragraphs = doc.getText().createEnumeration()
    while paragraphs.hasMoreElements():
        paragraph = paragraphs.nextElement()
        if not paragraph.supportsService("com.sun.star.text.Paragraph"):
            continue
        if paragraph.ParaStyleName == "Heading 1":
            out["headings"].append(paragraph.getString())
        section = paragraph.TextSection
        if section and section.Name.startswith("ZOTERO_BIBL") and paragraph.getString():
            out["indents"].append([paragraph.ParaLeftMargin, paragraph.ParaFirstLineIndent])
    publish(out)

def publish(out):
    path = os.environ["IBIS_TEST_PROBE"]
    with open(path + ".part", "w") as file:
        json.dump(out, file)
    os.replace(path + ".part", path)

def cite_in_bibliography(*_):
    from ibis_writer import BIBLIOGRAPHY, CITATION, Writer, WriterError

    doc = document()
    sections = doc.getTextSections()
    name = next(name for name in sections.getElementNames() if name.startswith(BIBLIOGRAPHY))
    cursor = doc.getCurrentController().getViewCursor()
    cursor.gotoRange(sections.getByName(name).getAnchor().getStart(), False)
    cursor.goRight(1, False)
    try:
        writer = Writer(doc, live=True)
        writer.read()
        writer.project(CITATION + "fixture", False, False)
    except WriterError as error:
        publish({"error": str(error)})
    else:
        publish({"error": None})

def undo(*_):
    document().getUndoManager().undo()

def redo(*_):
    document().getUndoManager().redo()

def end(*_):
    document().getCurrentController().getViewCursor().gotoEnd(False)

def start(*_):
    doc = document()
    doc.getCurrentController().getViewCursor().gotoRange(doc.getText().getStart(), False)

def edit_citation(*_):
    from ibis_session import once

    doc = document()
    once(doc, "kept-edited")  # Nobody is here to close the message that names the edit.
    mark = doc.getReferenceMarks().getByIndex(0)
    cursor = doc.getText().createTextCursorByRange(mark.getAnchor().getStart())
    cursor.goRight(1, False)
    cursor.goRight(4, True)
    cursor.setString("Vale manually corrected")

g_exportedScripts = (probe, cite_in_bibliography, undo, redo, end, start, edit_citation)
`);
  const oxt = join(folder, "probe.oxt");
  execFileSync("python3", ["-m", "zipfile", "-c", oxt, join(root, "META-INF"), join(root, "description.xml"), join(root, "python")]);
  execFileSync(unopkg, ["add", installation, oxt], { env, stdio: "ignore" });
}
