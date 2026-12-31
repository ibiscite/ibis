// SPDX-License-Identifier: MIT
// The real pane in Chromium, served by the built command with an invented
// library, over the stand-in for Word that office.test.mjs uses.
// PLAYWRIGHT names playwright-core's folder; without it these tests skip.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { deadlineMs } from "./deadlines.generated.mjs";

const playwright = process.env.PLAYWRIGHT;
const skip = playwright ? false : "set PLAYWRIGHT to playwright-core's folder";
const executable = process.env.IBIS;
let folder, server, browser, standIn, key;

before(async () => {
  if (skip) return;
  folder = await mkdtemp(join(tmpdir(), "ibis-word-pane-"));
  await writeFile(join(folder, "numbered.pdf"), inventedPdf(7));
  await writeFile(join(folder, "unnumbered.pdf"), inventedPdf(null));
  await writeFile(join(folder, "refs.bib"), `@book{vale2024, file = {numbered.pdf}, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}, publisher = {Imaginary Press}}
@article{fen2023, file = {unnumbered.pdf}, author = {Fen, Rowan}, title = {Clouds over invented hills}, journal = {Journal of Made-up Weather}, year = {2023}, volume = {4}, pages = {1--9}}
@article{moss2020x, file = {numbered.pdf}, author = {Moss, Tern}, title = {Invented mirrors}, journal = {Journal of Invented Places}, year = {2020}}
@article{moss2020y, file = {numbered.pdf}, author = {Moss, Tern}, title = {Invented lanterns}, journal = {Journal of Invented Places}, year = {2020}}
`);
  execFileSync("openssl", ["req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes",
    "-keyout", join(folder, "localhost-key.pem"), "-out", join(folder, "localhost.pem"), "-days", "2",
    "-subj", "/CN=Ibis Word localhost", "-addext", "subjectAltName=DNS:localhost"], { stdio: "ignore" });
  key = createHash("sha256").update(await readFile(join(folder, "localhost-key.pem"))).update("ibis word pane").digest("hex");
  // The picker opens the app's own library, in a profile of its own.
  const config = join(folder, "profile");
  const profile = join(config, process.platform === "darwin" ? "com.ibiscite.ibis.native" : "com.ibiscite.ibis.nightly");
  await mkdir(profile, { recursive: true });
  await writeFile(join(config, ".ibis-test-profile"), "", { flag: "wx" });
  await writeFile(join(profile, "settings.json"), JSON.stringify({ schema_version: 2, library: { bibtex: join(folder, "refs.bib") } }));
  const env = { ...process.env, IBIS_CONFIG_DIR: config };
  Object.assign(env, { HOME: folder, XDG_CONFIG_HOME: join(folder, "config"), XDG_CACHE_HOME: join(folder, ".cache"),
    XDG_DATA_HOME: join(folder, "data"), XDG_RUNTIME_DIR: folder, IBIS_TEST_PROFILE: "1",
    USERPROFILE: folder, APPDATA: join(folder, "config"), LOCALAPPDATA: join(folder, "data") });
  server = spawn(executable, ["word", "serve", "--with-app", "--test-certificate", folder], { env, stdio: ["pipe", "pipe", "inherit"] });
  await once(server.stdout, "data");
  const source = await readFile(new URL("./office.test.mjs", import.meta.url), "utf8");
  standIn = `const assert = Object.assign((ok, note) => { if (!ok) throw Error(note); }, {
    ok(value, note) { if (!value) throw Error(note); },
    equal(a, b, note) { if (a !== b) throw Error(note ?? a + " is not " + b); },
    deepEqual(a, b) { if (JSON.stringify(a) !== JSON.stringify(b)) throw Error("not equal"); },
    match(a, b) { if (!b.test(a)) throw Error("no match"); },
  });
  ${source.slice(source.indexOf("function runXml("), source.indexOf("function confirm(found"))}
  const word = window.word = new Word();
  window.Field = Field;
  window.Word = { run: (work) => work(word.context) };
  const HostType = { Word: "Word", PowerPoint: "PowerPoint", Excel: "Excel" };
  const PlatformType = { PC: "PC", Mac: "Mac" };
  window.Office = {
    HostType, PlatformType, EventType: {},
    context: { requirements: { isSetSupported: (name) => name === "WordApi" }, document: {} },
    onReady: (ready) => ready({ host: "Word", platform: "PC" }),
  };`;
  const { chromium } = createRequire(import.meta.url)(playwright);
  browser = await chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {});
});
after(async () => {
  if (!folder) return;
  await browser?.close();
  server?.kill();
  // Windows lets go of the files a moment after the server ends.
  await rm(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
});

async function pane(officeTheme, host = "Word") {
  const context = await browser.newContext({ ignoreHTTPSErrors: true, locale: "en-US" });
  const page = await context.newPage();
  await page.route("https://appsforoffice.microsoft.com/**", (route) => route.fulfill({
    contentType: "text/javascript", body: `{${standIn}
      Office.context.officeTheme = ${JSON.stringify(officeTheme)};
      Office.onReady = ready => ready({ host: ${JSON.stringify(host)}, platform: "PC" });
    }`,
  }));
  await page.goto(`https://localhost:37477/taskpane.html?key=${key}`);
  await page.locator("#insert").waitFor();
  return page;
}

const texts = (page) => page.evaluate(() => word.texts());
const status = async (page) => (await page.locator("#status").isVisible())
  ? page.evaluate(() => `${document.querySelector("#status").getAttribute("intent")}: ${document.querySelector("#status-text").textContent}`) : "";
const idle = (page) => page.waitForFunction(() => !document.querySelector("#views").inert);

// The list that stood there before never counts: Return on it cites nothing.
async function search(page, query) {
  const heard = page.waitForResponse((response) => {
    const frame = response.url().endsWith("/rpc") && response.request().postDataJSON()?.params?.frame;
    return frame && frame.method === "picker/typed" && frame.params.text === query;
  });
  await page.locator("#query input").fill(query);
  await heard;
  await page.waitForFunction((word) => {
    const list = document.querySelector("#results");
    return !list.closest("[aria-busy=true]") && list.querySelector(".choice")?.textContent.toLowerCase().includes(word);
  }, query.split(" ")[0]);
  await page.waitForFunction(() => !document.querySelector("#insert").disabled);
}
async function cite(page, query) {
  await search(page, query);
  const before = await page.evaluate(() => word.main.length);
  await page.locator("#query input").press("Enter");
  await page.waitForFunction((count) => word.main.length > count, before);
  await idle(page);
  // The pane starts the next search by itself once the citation is in.
  for (let turn = 0; turn < 50 && await page.locator("#query input").inputValue(); turn += 1) await page.waitForTimeout(50);
}
async function restyle(page, id) {
  await page.locator("#tab-document").click();
  await idle(page);
  if (!await page.locator("#style").isVisible()) await page.locator("summary").click();
  const input = page.locator("#style input");
  await input.fill(id);
  await input.press("Tab");
  await page.waitForTimeout(200);
  await idle(page);
}

test("Office colours survive a system change", { skip }, async () => {
  const page = await pane({ bodyBackgroundColor: "#fff", bodyForegroundColor: "#111" });
  await page.emulateMedia({ colorScheme: "light" });
  await page.emulateMedia({ colorScheme: "dark" });
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.equal(await page.locator("html").getAttribute("data-theme"), "light");
});

test("Excel resets the disabled Insert Citation label after closing Commands", { skip }, async () => {
  const page = await pane(undefined, "Excel");
  const query = page.locator("#query input");
  const insert = page.locator("#insert");
  await page.waitForFunction(() => document.querySelector("#query").control?.hasAttribute("aria-expanded"));
  const label = await insert.locator("[data-word=insert]").textContent();
  assert.equal(label, "Insert Citation");
  assert.ok(await insert.isDisabled());
  await query.press("Control+k");
  const commands = page.locator("#library-search > input.query");
  await commands.fill("Sort by Relevance");
  await page.waitForFunction(() => document.querySelector("#insert [data-word=insert]").textContent.includes("Relevance"));
  await commands.press("Escape");
  await commands.waitFor({ state: "hidden" });
  await insert.waitFor();
  assert.ok(await insert.isDisabled());
  assert.equal(await insert.locator("[data-word=insert]").textContent(), label);
  await page.context().close();
});

test("one Return on a match that stands there cites it once, however early", { skip }, async () => {
  const page = await pane();
  // The pane has told Ibis the document's style by then, which would end the wait.
  await search(page, "vale");
  // Pressed in the drawing itself, before the citation is prepared.
  await page.evaluate(() => {
    const list = document.querySelector("#results");
    window.early = [];
    new MutationObserver((_, watch) => {
      const found = [...list.querySelectorAll(".choice")];
      if (found.length !== 1 || !found[0].textContent.includes("Clouds")) return;
      watch.disconnect();
      early.push(document.querySelector("#preview").getAttribute("aria-busy"));
      document.querySelector("#query").control.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    }).observe(list, { childList: true });
  });
  await page.locator("#query input").fill("clouds");
  await page.waitForFunction(() => word.main.length > 0);
  await page.waitForTimeout(400);
  assert.deepEqual(await page.evaluate(() => early), ["true"]);
  assert.deepEqual(await texts(page), ["(Fen, 2023)"]);
  assert.equal(await page.locator("#query input").inputValue(), "");
  await page.context().close();
});

// A single match has one Add control, on the result itself.
async function addMatch(page) {
  const add = page.locator('#results .row-actions [data-action^="add-row:"]');
  await add.waitFor();
  assert.equal(await add.locator("use").getAttribute("href"), "#icon-add");
  assert.ok(await add.getAttribute("aria-label"));
  assert.equal(await page.locator("#add").isVisible(), false);
  await add.click();
  await page.locator("#basket-items .basket-item").waitFor();
}

test("the picker names the library and holds the removal receipt under the pointer or focus", { skip }, async () => {
  const page = await pane();
  const pauses = [];
  page.on("request", request => {
    if (!request.url().endsWith("/rpc") || request.method() !== "POST") return;
    const touch = request.postDataJSON()?.params?.frame?.params?.what;
    if (touch?.touch === "pause-notice") pauses.push(touch);
  });
  await search(page, "vale lanterns");
  assert.match(await page.locator("#cite .picker-library").textContent(), /refs/);
  assert.equal(await page.locator("#insert use").getAttribute("href"), "#icon-checkmark");
  await addMatch(page);
  await page.locator('#basket-items [data-action^="remove:"]').click();
  const undo = page.locator('#cite [data-action^="undo-remove-"]');
  await undo.hover();
  await undo.focus();
  await page.mouse.move(0, 0);
  const resumed = page.waitForRequest(request => request.url().endsWith("/rpc") &&
    request.postDataJSON()?.params?.frame?.params?.what?.paused === false);
  await page.locator("#query input").focus();
  await resumed;
  const say = Number((await undo.getAttribute("data-action")).slice("undo-remove-".length));
  assert.deepEqual(pauses.map(p => [p.say, p.paused]), [[say, true], [say, false]]);
  await undo.click();
  await page.locator("#basket-items .basket-item").waitFor();
  await page.locator("#insert").click();
  await page.waitForFunction(() => word.main.length > 0);
  assert.deepEqual(await texts(page), ["(Vale, 2024)"]);
});

test("a short pane keeps insertion visible with a long citation and open preferences", { skip }, async () => {
  const page = await pane({ bodyBackgroundColor: "#222", bodyForegroundColor: "#eee" });
  await page.setViewportSize({ width: 320, height: 1100 });
  await search(page, "vale lanterns");
  await page.locator("#preview").waitFor();
  assert.equal(await page.locator("html").getAttribute("data-theme"), "dark");
  assert.ok(await page.locator("#tabs").evaluate(tabs => getComputedStyle(tabs).scrollbarColor !== "auto"));
  const gap = await page.locator(".cite-footer").evaluate(footer =>
    footer.getBoundingClientRect().top - document.querySelector("#preview").getBoundingClientRect().bottom);
  assert.ok(gap >= 0 && gap < 100, `the footer should stay close to the preview, got ${gap}px`);
  await page.setViewportSize({ width: 220, height: 320 });
  await addMatch(page);
  await idle(page);
  await page.locator("#basket-items li").first().evaluate(item => {
    for (let i = 0; i < 20; i++) item.parentElement.append(item.cloneNode(true));
  });
  const inside = (selector) => page.locator(selector).evaluate(node => {
    const box = node.getBoundingClientRect();
    return box.height > 0 && box.top >= 0 && box.bottom <= innerHeight;
  });
  const scrolls = (selector) => page.locator(selector).evaluate(node => node.clientHeight > 0 && node.scrollHeight > node.clientHeight);
  assert.ok(await scrolls("#cite .scroller"));
  assert.equal(await page.locator(".citation-fields").evaluate(node => getComputedStyle(node).overflowY), "visible");
  assert.ok(await inside("#insert"));
  assert.equal(await page.locator("#add").isVisible(), false);
  await page.locator("#tab-document").click();
  await idle(page);
  await page.locator("summary").click();
  assert.ok(await scrolls(".document-shelf details"));
  assert.ok(await inside("#bibliography"));
});

// The stand-in refuses the read after the write, as Word does while a dialog
// is open. The citation is in the document by then.
test("a citation Word has is not reported as failed when only the list cannot be read", { skip }, async () => {
  const page = await pane();
  await page.evaluate(() => {
    const { run } = Word;
    Word.run = (work) => (word.main.length && !window.ready ? Promise.reject(Error("GeneralException")) : run(work));
  });
  await cite(page, "vale lanterns");
  assert.deepEqual(await texts(page), ["(Vale, 2024)"]);
  assert.doesNotMatch(await status(page), /^error/);
});

test("a citation that takes too long says that nothing went in, and the next try cites it", { skip }, async () => {
  const page = await pane();
  await search(page, "vale lanterns");
  // The first formatting of a long document, whose answer comes too late.
  let answer;
  const asked = new Promise((resolve) => {
    void page.route("**/rpc", async (route) => {
      if (answer || route.request().postDataJSON().method !== "edit") return route.continue();
      const late = new Promise((release) => { answer = release; });
      resolve();
      await late;
      return route.continue();
    });
  });
  await page.clock.install();
  await page.locator("#query input").press("Enter");
  await asked;
  // Expire the write while there is still time to report the failed delivery.
  await page.clock.fastForward(deadlineMs["picker/done"] - 1_000);
  await idle(page);
  assert.equal(await status(page), "error: Nothing was added. Ibis ran out of time, which can happen in a long document. Try again.");
  answer();
  await page.clock.runFor(1000);
  await page.waitForTimeout(500);
  assert.deepEqual(await texts(page), []);
  await page.clock.resume();
  await page.locator("#query input").press("Enter");
  await page.waitForTimeout(100);
  await idle(page);
  assert.deepEqual(await texts(page), ["(Vale, 2024)"]);
});

// The picker reads the PDF itself, including the printed label, on review and delivery.
function inventedPdf(page) {
  const text = "BT /F1 12 Tf 50 700 Td (The harbour was charted.) Tj ET";
  const labels = page ? `/PageLabels << /Nums [0 << /S /D /St ${page} >>] >>` : "";
  const objects = [
    `<< /Type /Catalog /Pages 2 0 R ${labels} >>`,
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    `<< /Length ${text.length} >>\nstream\n${text}\nendstream`,
  ];
  let pdf = "%PDF-1.7\n";
  let table = "xref\n0 6\n0000000000 65535 f \n";
  objects.forEach((object, index) => {
    table += String(pdf.length).padStart(10, "0") + " 00000 n \n";
    pdf += `${index + 1} 0 obj\n${object}\nendobj\n`;
  });
  return pdf + table + `trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n${pdf.length}\n%%EOF\n`;
}

test("a quotation is cited to its own paper, whatever the search and the citation hold", { skip }, async () => {
  const page = await pane();
  const passages = async () => {
    await page.locator("#find-pdf").click();
    await page.locator("#pdf-query input").fill("harbour");
    await page.locator(".passage-actions").waitFor();
  };
  await search(page, "vale lanterns");
  await passages();
  await page.locator("#insert-form").evaluate(form => {
    form.addEventListener("submit", () => { form.dataset.unexpectedSubmit = "true"; }, { once: true });
  });
  await page.locator("#pdf-query input").press("Enter");
  assert.equal(await page.locator("#insert-form").getAttribute("data-unexpected-submit"), null);
  // Typing closes the old PDF even while its paper is still the marked row.
  let finishTyping;
  const typing = new Promise(resolve => { finishTyping = resolve; });
  await page.route("**/rpc", async route => {
    const frame = route.request().postDataJSON()?.params?.frame;
    if (frame?.method === "picker/typed" && frame.params.text === "fen clouds") await typing;
    return route.fallback();
  });
  const searched = search(page, "fen clouds");
  try {
    await page.locator("#pdf").waitFor({ state: "hidden", timeout: 2000 });
    assert.equal(await page.locator("#find-pdf").isHidden(), true);
  } finally {
    finishTyping();
    await searched;
  }
  await addMatch(page);
  await idle(page);
  // Two papers fit equally well, so the first is only shown as current.
  await search(page, "moss 2020");
  await passages();
  await page.locator(".passage-actions fluent-button").nth(1).click();
  await page.waitForTimeout(300);
  await idle(page);
  assert.match((await texts(page)).join("\n"), /harbour was charted[^]*Fen, 2023; Moss, 2020, p. 7/);
});

test("a quotation without a printed page brings its paper into a citation the search began", { skip }, async () => {
  const page = await pane();
  await cite(page, "fen clouds");
  // After a finished search, the paper cited before is offered for the next one.
  // Opening its PDF waits for the search that contains the separator.
  await page.locator("#query input").fill("vale;");
  await page.locator("#find-pdf").click();
  assert.match(await page.locator("#pdf-reference").textContent(), /Clouds/);
  await page.locator("#pdf-query input").fill("harbour");
  await page.locator(".passage-actions fluent-button").nth(1).click();
  await page.waitForFunction(() => word.main.length > 1 || document.querySelector('#status[intent="error"]:not([hidden])'));
  await idle(page);
  assert.match((await texts(page)).join("\n"), /harbour was charted[^]*Fen, 2023; Vale, 2024/, await status(page));
});

test("a quotation never lands beside another work that took its paper's key", { skip }, async () => {
  const page = await pane();
  await search(page, "vale lanterns");
  let replaced = false;
  await page.route("**/rpc", async (route) => {
    const call = route.request().postDataJSON();
    const what = call.params.frame?.params?.what;
    if (what?.touch !== "passage") return route.fallback();
    // The old picker returned a citation in the reply. Now the passage press
    // carries the fingerprint seen before another work took the same key.
    what.cite = what.cite.replace(/^./, first => first === "0" ? "1" : "0");
    replaced = true;
    return route.continue({postData: JSON.stringify(call)});
  });
  await page.locator("#find-pdf").click();
  await page.locator("#pdf-query input").fill("harbour");
  await page.locator(".passage-actions fluent-button").nth(1).click();
  await page.waitForTimeout(300);
  await idle(page);
  assert.ok(replaced);
  assert.deepEqual(await texts(page), []);
  assert.match(await status(page), /no longer the reference the words came from/);
  assert.equal(await page.locator(".basket-item").count(), 0);
  assert.equal(await page.locator("#locator .locator-value input").inputValue(), "");
});

test("a page that conflicts with the citation stays out of the next one", { skip }, async () => {
  const page = await pane();
  await search(page, "vale lanterns");
  await page.locator('.typed-item [data-action="details"]').click();
  await page.locator("#locator .locator-value input").fill("3");
  await page.locator('[data-action="finish-details"]').click();
  await idle(page);
  await search(page, "vale lanterns");
  await page.locator("#find-pdf").click();
  await page.locator("#pdf-query input").fill("harbour");
  await page.locator(".passage-actions fluent-button").nth(1).click();
  await page.waitForTimeout(300);
  await idle(page);
  assert.match(await status(page), /already in the citation with other details/);
  assert.equal(await page.locator("#locator .locator-value input").inputValue(), "");
});

test("passages found late stay out of another paper's panel", { skip }, async () => {
  const page = await pane();
  let answer;
  let asked = 0;
  await page.route("**/rpc", async (route) => {
    const { method, params } = route.request().postDataJSON();
    if (method === "attachments") {
      const file = { id: JSON.stringify(params.item.value), media_type: "application/pdf", text: "available" };
      return route.fulfill({ json: { ok: true, data: { attachments: [file] } } });
    }
    if (method !== "find") return route.fallback();
    if (asked++) return;
    await new Promise((resolve) => { answer = resolve; });
    await route.fulfill({ json: { ok: true, data: { passages: [
      { text: "The harbour was charted.", quote: "harbour", cite_page: "7", pdf_page: 1 },
    ] } } });
  });
  const open = async (query) => {
    await search(page, query);
    await page.locator("#find-pdf").click();
    await page.locator("#pdf-query input").fill("harbour");
  };
  await open("vale lanterns");
  await page.waitForTimeout(400);
  await open("fen clouds");
  answer();
  await page.waitForTimeout(300);
  assert.equal(await page.locator(".passage").count(), 0);
});

test("a quotation refused in a Zotero document names Zotero", { skip }, async () => {
  const page = await pane();
  await cite(page, "fen clouds");
  await page.evaluate(() => {
    const [field] = word.main;
    field.code = field.code.replace(/urn:ibis:\w+/g, "http://zotero.org/users/1/items/INVENTED").replace(/"ibisManaged":true,?/, "");
    word.caret = 1;
  });
  await search(page, "vale lanterns");
  await page.locator("#find-pdf").click();
  await page.locator("#pdf-query input").fill("harbour");
  await page.locator(".passage-actions fluent-button").nth(1).click();
  await page.waitForTimeout(300);
  await idle(page);
  assert.deepEqual(await texts(page), ["(Fen, 2023)"]);
  assert.match(await status(page), /Zotero manages these citations/);
});

test("the pane says when the bibliography stopped following the document, and restores it", { skip }, async () => {
  const page = await pane();
  await cite(page, "vale lanterns");
  await page.locator("#tab-document").click();
  await idle(page);
  await page.locator("#bibliography").click();
  await idle(page);
  await page.evaluate(() => {
    const list = word.main.at(-1);
    list.result.insertText(list.result.text.replace("Imaginary Press", "Imaginary Press, Oslo"), "Replace");
    word.caret = 0;
  });
  await page.locator("#tab-cite").click();
  await cite(page, "fen clouds");
  assert.match(await status(page), /^warning: .*bibliography was edited by hand/);
  await page.locator("#tab-document").click();
  await idle(page);
  await page.locator("#list-edited fluent-button").click();
  await idle(page);
  const [, , list] = await texts(page);
  assert.match(list, /Fen[^]*Vale/);
  assert.equal(await page.locator("#list-edited").isVisible(), false);
});

test("a restyle that leaves a citation as edited says so", { skip }, async () => {
  const page = await pane();
  await cite(page, "vale lanterns");
  await page.evaluate(() => word.main[0].result.insertText("(as Vale showed in 2024)", "Replace"));
  await restyle(page, "ieee");
  assert.deepEqual(await texts(page), ["(as Vale showed in 2024)"]);
  assert.match(await status(page), /1 kept as edited/);
});

test("the style menu still shows the document's style after a refused restyle", { skip }, async () => {
  const page = await pane();
  await cite(page, "vale lanterns");
  const shown = () => page.locator("#style input").inputValue();
  const before = await shown();
  await restyle(page, "no-such-style");
  assert.match(await status(page), /^error/);
  assert.equal(await shown(), before);
});

test("a restyle says when the new style prints no pages", { skip }, async () => {
  const page = await pane();
  await cite(page, "vale lanterns p. 7");
  await restyle(page, "nature");
  assert.match(await status(page), /^warning: The document now uses .*doesn’t print the pages/);
});

test("a placeholder without a match can't be ticked", { skip }, async () => {
  const page = await pane();
  await page.evaluate(() => ["[cite: Vale lanterns]", "[cite: nothing like this]"].forEach((text) => word.type(text)));
  await page.locator("#tab-clues").click();
  await page.locator("#find").click();
  await idle(page);
  const boxes = page.locator("#clue-results fluent-checkbox");
  await boxes.nth(1).click({ force: true });
  assert.deepEqual(await boxes.evaluateAll((all) => all.map((box) => [box.disabled, box.checked])), [[false, true], [true, false]]);
});

test("citations that are only text come back in one list: the sure ones with one press, the others after a look", { skip }, async () => {
  const page = await pane();
  await page.setViewportSize({ width: 320, height: 720 });
  const body = ["Clouds (Fen, 2023, p. 4) and lamps (Vale, 2024).", "Glass (Moss, 2020b) and reeds (Harrow, 2018)."];
  await page.evaluate((texts) => texts.forEach((text) => word.paragraph(text)), [...body, "References",
    "Fen, R. (2023). Clouds over invented hills. Journal of Made-up Weather, 4, 1–9.",
    "Harrow, J. (2018). A paper nobody has. Journal of Invented Places.",
    "Moss, T. (2020a). Invented lanterns. Journal of Invented Places.",
    "Moss, T. (2020b). Invented mirrors. Journal of Invented Places.",
    "Vale, A. (2024). Lanterns of the North. Imaginary Press."]);
  const paragraphs = () => page.evaluate(() => word.context.document.body.paragraphs.items.slice(0, 2).map(({ text }) => text.replaceAll("\u00a0", " ")));
  const rows = () => page.locator("#clue-results > li").allInnerTexts();
  const ticks = () => page.locator("#clue-results fluent-checkbox").evaluateAll((boxes) => boxes.map((box) => box.disabled ? "off" : box.checked));
  await page.locator("#tab-clues").click();
  await page.locator("#find-typed").click();
  await idle(page);
  assert.deepEqual(await ticks(), [true, true, false, "off"]);
  assert.equal(await page.locator("#cite-all").innerText(), "Repair 2");
  const shown = (await rows()).join("\n");
  assert.match(shown, /Settled by this document’s reference list[^]*Please look[^]*Moss, 2020b[^]*Invented mirrors[^]*Your text will say .?\(Moss, 2020\)[^]*Harrow, 2018[^]*Not in your library/);
  if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, "typed.png") });

  await page.locator("#cite-all").click();
  await idle(page);
  assert.equal(await status(page), "info: 2 citations work again. The old reference list is still plain text.");
  assert.deepEqual(await paragraphs(), body);
  assert.equal(await page.evaluate(() => word.main.filter((item) => item instanceof Field).length), 2);

  // Alone, the last one needs no letter, and the row says so before anything is written.
  assert.deepEqual(await ticks(), [false, "off"]);
  await page.locator("#clue-results fluent-checkbox").first().click();
  await page.waitForFunction(() => !document.querySelector("#cite-all").disabled);
  await page.locator("#cite-all").click();
  await idle(page);
  assert.match(await status(page), /Nothing changed yet: 1 citation would read differently/);
  assert.match((await rows()).join("\n"), /Your text will say .?\(Moss, 2020\)/);
  if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, "typed-says.png") });
  assert.deepEqual(await paragraphs(), body);
  await page.locator("#cite-all").click();
  await idle(page);
  assert.deepEqual(await paragraphs(), [body[0], "Glass (Moss, 2020) and reeds (Harrow, 2018)."]);
});

test("a citation in the text gets another reference, words around one, and loses one", { skip }, async () => {
  const page = await pane();
  await cite(page, "vale lanterns");
  await page.locator("#tab-document").click();
  await idle(page);
  const cited = async () => (await texts(page)).filter((text) => text.trim());
  const open = () => page.locator("#citation-0").click();
  const save = async () => {
    await page.locator("#edit-0 fluent-button[type=submit]").click();
    await page.waitForTimeout(100);
    await idle(page);
  };
  await open();
  // The only reference can't go: a citation without one says nothing.
  assert.equal(await page.locator("#edit-0 .remove").isVisible(), false);
  const add = async () => {
    await page.locator("#edit-0 .add-reference > fluent-button").click();
    await page.locator("#edit-0 .swap-picker input").fill("fen clouds");
    await page.locator("#edit-0 .swap-picker .choice", { hasText: "Clouds" }).first().waitFor();
    for (let turn = 0; turn < 20 && await page.locator("#edit-0 .swap-picker").count(); turn += 1) {
      await page.locator("#edit-0 .swap-picker input").press("Enter");
      await page.waitForTimeout(100);
    }
  };
  // Cancel leaves the citation as it was, whatever was added.
  await add();
  assert.equal(await page.locator("#edit-0 .reference").count(), 2);
  await page.locator("#edit-0 .editor-actions fluent-button").first().click();
  assert.deepEqual(await cited(), ["(Vale, 2024)"]);

  await open();
  await add();
  const first = page.locator("#edit-0 .reference").first();
  await first.locator(".reference-actions fluent-button").nth(1).click();
  await first.locator(".prefix input").fill("see");
  await first.locator(".suffix input").fill("in short");
  await save();
  assert.match((await cited())[0], /^\(Fen, 2023; see Vale, 2024,? in short\)$/);

  // What the citation says already is there to change, and one of the two goes.
  await open();
  assert.equal(await first.locator(".prefix input").inputValue(), "see");
  await page.locator("#edit-0 .remove").nth(1).click();
  await first.locator("fluent-checkbox").click();
  await first.locator(".suffix input").fill("");
  await save();
  assert.deepEqual(await cited(), ["(see 2024)"]);
});

test("citations Ibis says to swap can be swapped one after the other", { skip }, async () => {
  const page = await pane();
  await cite(page, "vale lanterns");
  await cite(page, "vale lanterns");
  await page.evaluate(() => {
    for (const field of word.main.filter((item) => item.code)) field.code = `${field.code.slice(0, 120)} `;
  });
  await page.locator("#tab-document").click();
  await idle(page);
  await page.evaluate(() => document.querySelector("#refresh").click());
  await page.waitForTimeout(300);
  await idle(page);
  const next = /try Swap.*Citation: \P{L}*\(Vale, 2024\)/u;
  assert.match(await status(page), next);
  const swap = async (index) => {
    const editor = `#edit-${index}`;
    await page.locator(`#citation-${index}`).click();
    await page.locator(`${editor} .reference fluent-button`).first().click();
    await page.locator(`${editor} .swap-picker input`).fill("fen clouds");
    await page.locator(`${editor} .swap-picker .choice`, { hasText: "Clouds" }).first().waitFor();
    // Return waits for rows that answer what is typed.
    for (let turn = 0; turn < 20 && await page.locator(`${editor} .swap-picker`).count(); turn += 1) {
      await page.locator(`${editor} .swap-picker input`).press("Enter");
      await page.waitForTimeout(100);
    }
    await page.locator(`${editor} fluent-button[type=submit]`).click();
    await page.waitForTimeout(100);
    await idle(page);
  };
  await swap(0);
  assert.deepEqual((await texts(page)).filter((text) => text.trim()), ["(Fen, 2023)", "(Vale, 2024)"]);
  assert.match(await status(page), next);
  await swap(1);
  assert.deepEqual((await texts(page)).filter((text) => text.trim()), ["(Fen, 2023)", "(Fen, 2023)"]);
  assert.equal(await status(page), "");
});
