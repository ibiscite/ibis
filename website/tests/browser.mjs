import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";

import { build } from "../build.mjs";

const { chromium } = createRequire(import.meta.url)("playwright-core");
const work = await mkdtemp(join(tmpdir(), "ibis-layout-"));
const output = join(work, "dist");
const origin = "https://ibis.test";
let browser;
before(async () => {
  await build(output);
  browser = await chromium.launch();
});
after(async () => {
  await browser?.close();
  await rm(work, { recursive: true, force: true });
});

for (const [width, colorScheme, javaScriptEnabled] of [
  [320, "light", false], [390, "dark", true], [768, "light", true], [1440, "dark", true],
]) {
  test(`Get at ${width}px in ${colorScheme}${javaScriptEnabled ? "" : " without JavaScript"}`, async () => {
    const page = await browser.newPage({
      viewport: { width, height: 900 }, colorScheme, javaScriptEnabled, reducedMotion: "reduce",
    });
    try {
      await page.route("**/*", route => {
        const url = new URL(route.request().url());
        if (url.origin !== origin) return route.abort();
        const path = url.pathname.endsWith("/") ? url.pathname + "index.html" : url.pathname;
        return route.fulfill({ path: join(output, path) });
      });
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
      const links = page.locator(".platform a");
      const hrefs = await links.evaluateAll(items => items.map(link => link.getAttribute("href")));
      await links.first().focus();
      for (const href of hrefs) {
        assert.equal(await page.locator(":focus").getAttribute("href"), href);
        await page.keyboard.press("Tab");
      }
    } finally {
      await page.close();
    }
  });
}
