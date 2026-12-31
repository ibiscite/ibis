import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";

import { build } from "../build.mjs";

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT || "playwright-core");
const work = await mkdtemp(join(tmpdir(), "ibis-layout-"));
const output = join(work, "dist");
const origin = "https://ibis.test";
let browser;
before(async () => {
  await build(output);
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
});
after(async () => {
  await browser?.close();
  await rm(work, { recursive: true, force: true });
});

async function sitePage(width, options = {}) {
  const page = await browser.newPage({ viewport: { width, height: 900 }, reducedMotion: "reduce", ...options });
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    const path = url.pathname.endsWith("/") ? url.pathname + "index.html" : url.pathname;
    return route.fulfill({ path: join(output, path) });
  });
  return page;
}

for (const [width, colorScheme, javaScriptEnabled] of [
  [320, "light", false], [390, "dark", true], [768, "light", true], [1440, "dark", true],
]) {
  test(`Get at ${width}px in ${colorScheme}${javaScriptEnabled ? "" : " without JavaScript"}`, async () => {
    const page = await sitePage(width, { colorScheme, javaScriptEnabled });
    try {
      await page.goto(origin + "/get/");
      assert.equal(await page.locator(".index-content nav a").count(), 6);
      assert.equal(await page.locator(".index-content [aria-current=page]").getAttribute("href"), "/get/");
      const layout = await page.evaluate(() => {
        const bounds = element => element.getBoundingClientRect().toJSON();
        return {
          viewport: document.documentElement.clientWidth,
          contentWidth: document.documentElement.scrollWidth,
          nav: bounds(document.querySelector(".index nav ul")),
          navKeys: [...document.querySelectorAll(".index nav .key")].map(bounds),
          packages: [...document.querySelectorAll(".platform .rows a")].map(link => ({
            row: bounds(link),
            label: bounds(link.querySelector("strong")),
            format: bounds(link.querySelector("span")),
            arrow: bounds(link.querySelector(".arrow")),
          })),
        };
      });
      assert.equal(layout.viewport, width);
      assert.equal(layout.contentWidth, width, "the page fits without horizontal scrolling");
      if (width >= 375) {
        for (const key of layout.navKeys) {
          assert.ok(key.left >= layout.nav.left && key.right <= layout.nav.right, "every navigation key fits");
        }
      }
      assert.equal(layout.packages.length, 3);
      for (const { row, label, format, arrow } of layout.packages) {
        assert.ok(row.left >= 0 && row.right <= width && row.height >= 44, "a full download row is in reach");
        assert.ok(format.right <= arrow.left && label.right <= arrow.left, "the text clears the arrow");
        if (width < 640) assert.ok(label.bottom <= format.top, "the package format wraps below its label");
      }
      assert.equal(await page.locator(".download-help:visible").count(), 0);
      const links = page.locator(".platform a:visible");
      const hrefs = await links.evaluateAll(items => items.map(link => link.getAttribute("href")));
      await links.first().focus();
      for (const href of hrefs) {
        assert.equal(await page.locator(":focus").getAttribute("href"), href);
        await page.keyboard.press("Tab");
      }
      for (const [platform, file] of [
        ["mac", "Ibis-macOS-Apple-silicon.dmg"], ["windows", "Ibis-Windows-x64.exe"], ["linux", "Ibis-Linux-x64.run"],
      ]) {
        await page.goto(`${origin}/get/#download-${platform}`);
        const help = page.locator(".download-help:visible");
        assert.equal(await help.count(), 1);
        assert.equal(await help.locator("code").textContent(), file);
        assert.equal(await help.locator("a").getAttribute("href"), "https://github.com/ibiscite/ibis/releases?expanded=true");
        assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width);
        await page.keyboard.press("Tab");
        assert.ok(await help.locator("a:focus").count(), "keyboard reaches the release list");
        await page.keyboard.press("Tab");
        assert.equal(await page.locator(":focus").getAttribute("href"), `/download/${platform}`, "retry the same file");
      }
      await page.locator('footer a[href="/#help"]').click();
      await page.locator("#help").waitFor();
      assert.equal(new URL(page.url()).hash, "#help");
      assert.equal(await page.locator('#help a[href="mailto:diyanko@ibiscite.org"]').count(), 1);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width);
    } finally {
      await page.close();
    }
  });
}

async function pickerPage(t, width) {
  const page = await sitePage(width);
  t.after(() => page.close());
  await page.goto(origin + "/#try");
  await page.locator(".picker input").focus();
  return page;
}

test("Escape from Clear search returns to search, then closes and reopens the picker", async t => {
  const page = await pickerPage(t, 390);
  const input = page.getByRole("combobox", { name: "Search the sample library" });
  await input.fill("no matching paper");
  const status = page.locator("[data-picker]").getByRole("status");
  assert.equal(await status.filter({ hasText: "No matching references" }).count(), 1);
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  assert.equal(await page.locator(":focus").textContent(), "Clear search");
  await page.keyboard.press("Escape");
  assert.equal(await input.inputValue(), "");
  assert.equal(await status.filter({ hasText: "3 results" }).count(), 1);
  assert.ok(await input.evaluate(node => node === document.activeElement));
  await page.keyboard.press("Escape");
  assert.equal(await page.locator(":focus").textContent(), "Open the picker again");
  await page.keyboard.press("Enter");
  assert.ok(await input.evaluate(node => node === document.activeElement));
});

test("holding Return to copy does not paste until the next press", async t => {
  const page = await pickerPage(t, 320);
  await page.keyboard.down("Enter");
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  assert.equal(await page.locator(".paste-slot:focus").count(), 1);
  await page.keyboard.press("Enter");
  assert.equal(await page.locator("[data-result] code").textContent(), "[@watson1953molecular]");
});

test("a citation of all three references fits in the draft at every width", async t => {
  const page = await pickerPage(t, 480);
  await page.locator(".picker select").selectOption("parencite");
  await page.locator(".picker input").focus();
  for (const key of ["Shift+Enter", "ArrowDown", "Shift+Enter", "ArrowDown", "Shift+Enter", "Enter", "Enter"]) {
    await page.keyboard.press(key);
  }
  const draft = page.locator("[data-result]");
  assert.equal(await draft.locator("code").textContent(), "\\parencites{watson1953molecular}{darwin1859origin}{vaswani2017attention}");
  for (const width of [480, 320, 768, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    assert.ok(await draft.evaluate(node => node.scrollWidth <= node.clientWidth), `draft fits at ${width}px`);
  }
});

test("a refused clipboard write gives visible guidance that clears on retry", async t => {
  const page = await sitePage(320);
  t.after(() => page.close());
  await page.addInitScript(() => {
    let refused = true;
    Object.defineProperty(navigator, "clipboard", { value: {
      async writeText(command) {
        if (refused) { refused = false; throw new Error("Clipboard unavailable"); }
        window.copied = command;
      },
    } });
  });
  await page.goto(origin + "/cli/");
  const install = page.locator("#install");
  const copy = install.getByRole("button", { name: "Copy", exact: true });
  await copy.click();
  const status = install.getByRole("status");
  assert.equal(await status.count(), 1);
  assert.match(await status.textContent(), /select the command/i);
  assert.ok(await status.isVisible());
  assert.ok(await install.evaluate(node => node.scrollWidth <= node.clientWidth));
  await copy.click();
  assert.equal(await page.evaluate(() => window.copied), "brew install ibiscite/tap/ibis");
  assert.equal(await status.textContent(), "Copied");
});

test("commands are readable without inert copy buttons when JavaScript is off", async t => {
  const page = await sitePage(390, { javaScriptEnabled: false });
  t.after(() => page.close());
  await page.goto(origin + "/cli/");
  assert.equal(await page.locator("#install pre").textContent(), "brew install ibiscite/tap/ibis");
  assert.equal(await page.locator(".copy:visible").count(), 0);
});

test("phone layouts keep the action names visible for touch and keyboard", async t => {
  for (const hasTouch of [false, true]) {
    const page = await sitePage(320, { hasTouch });
    t.after(() => page.close());
    await page.goto(origin + "/#try");
    await page.locator(".picker select").selectOption("parencite");
    await page.locator(".picker input").focus();
    for (const key of ["Shift+Enter", "ArrowDown", "Shift+Enter"]) await page.keyboard.press(key);
    const actions = page.locator(".picker-actions button");
    assert.deepEqual(await actions.locator(".picker-action-label").allTextContents(), ["Remove", "Copy 2 as \\parencite"]);
    for (const button of await actions.all()) {
      assert.ok(await button.evaluate(node => {
        const label = node.querySelector(".picker-action-label").getBoundingClientRect();
        const box = node.getBoundingClientRect();
        return label.width > 1 && label.left >= box.left && label.right <= box.right && box.right <= innerWidth;
      }));
    }
  }
});
