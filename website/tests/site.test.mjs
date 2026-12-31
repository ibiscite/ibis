import assert from "node:assert/strict";
import { access, mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";

import { build } from "../build.mjs";

const site = "https://ibiscite.org";
const work = await mkdtemp(join(tmpdir(), "ibis-site-"));
const output = join(work, "dist");
const read = file => readFile(join(output, file), "utf8");
before(() => build(output));
after(() => rm(work, { recursive: true, force: true }));

test("release links are built for all three systems without pinning a version", async () => {
  const html = await read("get/index.html");
  const links = [...html.matchAll(/href="(\/download\/[^"]+)"/g)].map(match => match[1]);
  assert.deepEqual(links, ["/download/mac", "/download/windows", "/download/linux"]);
  assert.doesNotMatch(html, /releases\/download\/|\{\{[\w-]+\}\}/);
  assert.ok(!(await readdir(output)).includes("tests"));
});

test("only public canonical pages appear in the sitemap", async () => {
  const routes = ["/", "/get/", "/features/", "/cli/"];
  const sitemap = await read("sitemap.xml");
  const listed = [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map(match => match[1]);
  assert.deepEqual(listed, routes.map(route => site + route));
  assert.equal(await read("robots.txt"), `User-agent: *\nAllow: /\n\nSitemap: ${site}/sitemap.xml\n`);
  for (const route of routes) {
    const html = await read(route + "index.html");
    assert.ok(html.includes(`rel="canonical" href="${site}${route}"`), route);
    assert.doesNotMatch(html, /<meta name="robots"[^>]*noindex/, route);
  }
  assert.match(await read("404.html"), /<meta name="robots" content="noindex">/);
});

test("the published header file preserves page protections and preview noindex", async () => {
  const rules = new Map((await read("_headers"))
    .replace(/^#.*\n/gm, "").trim().split(/\n\n+/)
    .map(block => {
      const [pattern, ...headers] = block.split("\n").map(line => line.trim());
      return [pattern, headers];
    }));
  const pages = rules.get("/*");
  assert.ok(pages.includes("Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"));
  for (const header of [
    "Referrer-Policy: strict-origin-when-cross-origin", "X-Content-Type-Options: nosniff",
    "X-Frame-Options: DENY", "Permissions-Policy: camera=(), microphone=(), geolocation=()", "Cache-Control: no-cache",
  ]) assert.ok(pages.includes(header), header);
  for (const path of ["/setup", "/setup.md"]) {
    assert.deepEqual(rules.get(path), ["Content-Type: text/markdown; charset=utf-8"]);
  }
  assert.equal(await read("setup"), await read("setup.md"));
  assert.deepEqual(rules.get("/llms.txt"), ["Content-Type: text/plain; charset=utf-8"]);
  for (const path of ["/assets/*", "/shots/*"]) {
    assert.deepEqual(rules.get(path), ["! Cache-Control", "Cache-Control: public, max-age=3600, must-revalidate"]);
  }
  assert.deepEqual(rules.get("/assets/*.svg"), [
    "! Content-Security-Policy", "Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; sandbox",
  ]);
  assert.deepEqual([...rules].filter(([, headers]) => headers.some(header => /noindex/i.test(header))), [
    ["https://:version.:subdomain.workers.dev/*", ["X-Robots-Tag: noindex"]],
  ]);
});

test("assistant tabs link to sections of the setup guide", async () => {
  const html = await read("cli/index.html");
  const guide = html.match(/href="([^"]+)" data-agent-guide/)[1];
  assert.equal(guide, "https://github.com/ibiscite/ibis/blob/main/docs/connect-assistants.md");
  const headings = [...(await read("setup.md")).matchAll(/^## (.+)$/gm)]
    .map(([, title]) => "#" + title.toLowerCase().replaceAll(",", "").replaceAll(" ", "-"));
  for (const [, anchor] of html.matchAll(/data-guide="([^"]+)"/g)) assert.ok(headings.includes(anchor), anchor);
});

test("help is reachable from every page, including without a GitHub account", async () => {
  for (const path of ["index.html", "get/index.html", "features/index.html", "cli/index.html", "404.html"]) {
    assert.ok((await read(path)).includes('href="/#help"'), path);
  }
  const home = await read("index.html");
  const help = home.slice(home.indexOf('id="help"')).split("</section>")[0];
  for (const link of ["mailto:diyanko@ibiscite.org", "/discussions/categories/q-a", "/discussions/categories/ideas",
    "/issues/new?template=bug_report.yml", "/security/advisories/new"]) {
    assert.ok(help.includes(link + '"'), link);
  }
});

test("published links to repository files and folders resolve in this checkout", async () => {
  for (const path of ["index.html", "get/index.html", "features/index.html", "cli/index.html", "404.html"]) {
    const html = await read(path);
    assert.doesNotMatch(html, /\{\{[\w-]+\}\}/, path);
    for (const [, file] of html.matchAll(/href="https:\/\/github\.com\/ibiscite\/ibis\/(?:blob|tree)\/main\/([^"?#]+)/g)) {
      await access(new URL("../../" + file, import.meta.url));
    }
  }
});
