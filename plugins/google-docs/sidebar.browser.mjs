// SPDX-License-Identifier: MIT
// The real sidebar and picker in Chromium, served by the built command with an
// invented library, over the stand-in for Google's document.
// PLAYWRIGHT names playwright-core's folder; without it this test skips.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import http from "node:http";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";
import { FakeDoc } from "./fake.mjs";

const { IBIS: ibis, PLAYWRIGHT: playwright, CHROMIUM: executablePath } = process.env;
const skip = playwright ? false : "set PLAYWRIGHT to playwright-core's folder";

test("typing and arrows in the style list change nothing before the person settles", { skip, timeout: 120_000 }, async t => {
  const root = mkdtempSync(join(tmpdir(), "ibis-docs-sidebar-"));
  const profile = join(root, process.platform === "darwin" ? "com.ibiscite.ibis.native" : "com.ibiscite.ibis.nightly");
  writeFileSync(join(root, ".ibis-test-profile"), "", { flag: "wx" });
  mkdirSync(profile);
  const bib = join(root, "invented.bib");
  writeFileSync(bib, "@book{vale2024, author={Vale, Avery}, title={Lanterns of the North}, year={2024}}");
  writeFileSync(join(profile, "settings.json"), JSON.stringify({ schema_version: 2, library: { bibtex: bib }, google_docs: {} }));
  const env = { ...process.env, IBIS_CONFIG_DIR: root, IBIS_TEST_PROFILE: "1", IBIS_TEST_DOCS: "1", USERPROFILE: root, LOCALAPPDATA: root, XDG_RUNTIME_DIR: root };
  const daemon = spawn(ibis, ["daemon"], { env, stdio: "ignore" });
  const child = spawn(ibis, ["gdocs", "serve"], { env, stdio: ["pipe", "pipe", "inherit"] });
  const lines = createInterface({ input: child.stdout });
  let browser, relay;
  t.after(async () => {
    await browser?.close();
    relay?.close();
    for (const process of [child, daemon]) if (process.exitCode == null) {
      const exited = once(process, "exit");
      process.kill();
      await exited;
    }
    rmSync(root, { recursive: true, force: true, maxRetries: 5 });
  });
  const [port] = await once(lines, "line", { signal: AbortSignal.timeout(10_000) });
  // A test's Ibis listens at a port of its own, and its picker answers only the
  // page at the usual one. Everything else passes through as it is.
  relay = http.createServer((request, response) => {
    const headers = { ...request.headers, host: "127.0.0.1:" + port };
    if (headers.origin === here) headers.origin = "http://127.0.0.1:37478";
    const onward = http.request({ host: "127.0.0.1", port, path: request.url, method: request.method, headers }, answer => {
      response.writeHead(answer.statusCode, answer.headers);
      answer.pipe(response);
    });
    onward.on("error", () => response.destroy());
    response.on("close", () => onward.destroy());
    request.pipe(onward);
  });
  await once(relay.listen(0, "127.0.0.1"), "listening");
  const here = "http://127.0.0.1:" + relay.address().port;
  lines.on("line", line => child.stdin.write(JSON.stringify({ id: JSON.parse(line).id, allow: true }) + "\n"));
  const output = join(root, "addon");
  execFileSync(ibis, ["gdocs", "files", output, "--language", "en-US"], { env });
  const html = readFileSync(join(output, "sidebar.html"), "utf8").replaceAll("http://127.0.0.1:37478", here);
  const doc = new FakeDoc("", 0, readFileSync(join(output, "Code.gs"), "utf8"));

  const { chromium } = createRequire(import.meta.url)(playwright);
  browser = await chromium.launch({ executablePath, args: ["--disable-features=LocalNetworkAccessChecks"] });
  const page = await browser.newPage({ viewport: { width: 300, height: 900 } });
  await page.exposeFunction("inDocument", (name, args) => JSON.stringify(doc.context[name](...args) ?? null));
  await page.addInitScript(() => {
    window.google = { script: { run: { withSuccessHandler: done => ({ withFailureHandler: failed => new Proxy({}, {
      get: (_, name) => (...args) => { window.inDocument(name, args).then(answer => done(JSON.parse(answer)), failed); },
    }) }) } } };
  });
  const address = "https://n-invented1234567890-0lu-script.googleusercontent.com/";
  await page.route(address, route => route.fulfill({ contentType: "text/html; charset=utf-8", body: html }));
  await page.goto(address);
  await page.click("#connect");
  await page.click("#cite");
  await page.frameLocator("#picker iframe").locator("body").waitFor();
  await page.waitForFunction(() => document.activeElement.tagName === "IFRAME");
  // The list shows the only reference before anything is typed. Return cites it
  // once the picker has drawn the citation for what was typed, never before.
  await page.keyboard.insertText("Lanterns");
  await page.frameLocator("#picker iframe").getByText("(Vale, 2024)").first().waitFor();
  await page.keyboard.press("Enter");
  const text = () => doc.line.value;
  const until = async (work, wanted) => {
    for (let i = 0; i < 200 && await work() !== wanted; i++) await page.waitForTimeout(50);
    assert.equal(await work(), wanted, await page.textContent("#status"));
  };
  await until(text, "(Vale, 2024)");
  const styles = page.locator("#style"), apply = page.locator("#use-style");
  const idle = () => page.waitForFunction(() => !document.body.hasAttribute("aria-busy"));
  await idle();
  assert.equal(await apply.isVisible(), false);

  // Letters, slower than the browser joins them into one word too.
  const writes = doc.writes;
  await styles.focus();
  await page.keyboard.type("Chicago", { delay: 60 });
  await page.waitForTimeout(500);
  assert.match(await styles.evaluate(el => el.selectedOptions[0].text), /^Chicago/);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowUp");
  await page.waitForTimeout(500);
  assert.equal(doc.writes, writes);
  assert.equal(text(), "(Vale, 2024)");
  assert.equal(await apply.isVisible(), true);
  assert.match(await page.textContent("#status"), /hasn’t changed yet/);

  // Coming back from the document keeps the choice; Escape gives it up.
  await page.evaluate(() => dispatchEvent(new Event("focus")));
  await page.waitForTimeout(300);
  assert.match(await styles.evaluate(el => el.selectedOptions[0].text), /^Chicago/);
  await page.keyboard.press("Escape");
  assert.equal(await styles.inputValue(), "apa");
  assert.equal(await apply.isVisible(), false);
  assert.equal(await page.textContent("#status"), "");

  // Return uses the style, and so does the button that Tab reaches next.
  await page.keyboard.type("IEEE", { delay: 60 });
  assert.equal(await styles.inputValue(), "ieee");
  await page.keyboard.press("Enter");
  await until(text, "[1]");
  await idle();
  assert.equal(await apply.isVisible(), false);
  await page.waitForTimeout(1100); // The browser starts a new word.
  await page.keyboard.type(await styles.evaluate(el => [...el.options].find(o => o.value === "apa").text), { delay: 20 });
  assert.equal(await styles.inputValue(), "apa");
  assert.equal(text(), "[1]");
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.id), "use-style");
  await page.keyboard.press("Enter");
  await until(text, "(Vale, 2024)");
  await idle();
  assert.equal(await page.evaluate(() => document.activeElement.id), "style");

  // A choice made without the keyboard is settled at once.
  await styles.dispatchEvent("pointerdown");
  await styles.selectOption("ieee");
  await until(text, "[1]");
  await idle();

  // The open list, as the report had it: a click, then letters.
  await styles.click();
  await page.keyboard.type("Chicago", { delay: 60 });
  await page.waitForTimeout(500);
  assert.equal(text(), "[1]");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(500);
  await idle();
  if (await apply.isVisible()) await apply.click();
  await until(() => /^\[1\]$/.test(text()), false);
  assert.match(await styles.evaluate(el => el.selectedOptions[0].text), /^Chicago/);
});
