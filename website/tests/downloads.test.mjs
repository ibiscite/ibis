import assert from "node:assert/strict";
import { test } from "node:test";

import worker from "../worker.mjs";

const github = "https://github.com/ibiscite/ibis/releases";
const mac = "Ibis-macOS-Apple-silicon.dmg";
const windows = "Ibis-Windows-x64.exe";
const linux = "Ibis-Linux-x64.run";
const numbered = "v1.2.3";
const nightly = "nightly-20270102000000";
const url = (tag, name) => `${github}/download/${tag}/${name}`;
const asset = (tag, name) => ({ name, state: "uploaded", size: 1234, browser_download_url: url(tag, name) });
const release = (tag, published_at, ...assets) => ({
  tag_name: tag, draft: false, prerelease: tag.startsWith("nightly-"), published_at, assets,
});
const get = (platform, method = "GET") => worker.fetch(new Request(`https://ibiscite.org/download/${platform}`, { method }), {});

test("each public route selects the newest uploaded package for its platform", async t => {
  const releases = [
    release(numbered, "2027-01-01T10:00:00Z", asset(numbered, mac), asset(numbered, windows), asset(numbered, linux)),
    release(nightly, "2027-01-02T10:00:00Z", asset(nightly, mac), asset(nightly, linux)),
  ];
  const load = t.mock.method(globalThis, "fetch", async () => Response.json(releases));

  for (const [route, target, method] of [
    ["mac", url(nightly, mac), "GET"],
    ["windows/", url(numbered, windows), "HEAD"],
    ["linux", url(nightly, linux), "GET"],
  ]) {
    const response = await get(route, method);
    assert.equal(response.status, 302);
    assert.equal(response.headers.get("location"), target);
    assert.equal(response.headers.get("cache-control"), "public, max-age=60");
    assert.equal(response.headers.get("x-robots-tag"), "noindex");
    assert.equal(await response.text(), "");
  }
  const [endpoint, options] = load.mock.calls[0].arguments;
  assert.equal(endpoint, "https://api.github.com/repos/ibiscite/ibis/releases?per_page=30");
  assert.ok(["follow", "manual"].includes(options.redirect), "Cloudflare throws for any other value");
  assert.ok(options.signal instanceof AbortSignal);
});

test("drafts, wrong tags, and unverified assets do not become download links", async t => {
  const date = "2027-01-02T10:00:00Z";
  const upload = asset(nightly, windows);
  t.mock.method(globalThis, "fetch", async () => Response.json([
    null,
    { ...release(nightly, date, upload), draft: true },
    release(nightly, date, { ...upload, state: "starter" }, { ...upload, size: 0 }),
    release(nightly, date, asset(nightly, "Ibis-Windows-setup.exe")),
    release(nightly, date, { ...upload, browser_download_url: url(numbered, windows) }),
    release(nightly, date, { ...upload, browser_download_url: upload.browser_download_url.replace("github.com", "elsewhere.example") }),
    release(nightly, null, upload),
    { ...release(nightly, date, upload), prerelease: false },
    release("v1.2.4-rc.1", date, asset("v1.2.4-rc.1", windows)),
  ]));
  const response = await get("windows");
  assert.equal(response.status, 302);
  assert.equal(response.headers.get("location"), "/get/#download-windows");
  assert.equal(response.headers.get("cache-control"), "no-store");
});

test("an unavailable or malformed inventory sends each system to its own download help", async t => {
  const failure = t.mock.method(globalThis, "fetch");
  for (const load of [
    async () => new Response(null, { status: 403 }),
    async () => new Response("service error"),
    async () => Response.json({ message: "not a release list" }),
    async () => { throw new Error("network unavailable"); },
  ]) {
    failure.mock.mockImplementation(load);
    for (const platform of ["mac", "windows", "linux"]) {
      const response = await get(platform);
      assert.equal(response.status, 302);
      assert.equal(response.headers.get("location"), `/get/#download-${platform}`);
      assert.equal(response.headers.get("cache-control"), "no-store");
      assert.equal(response.headers.get("x-robots-tag"), "noindex");
    }
  }
});

test("static paths and unknown download routes go to the assets binding", async t => {
  const load = t.mock.method(globalThis, "fetch");
  const response = new Response("missing", { status: 404 });
  const env = { ASSETS: { fetch: t.mock.fn(async () => response) } };
  for (const [path, method] of [["/get/", "GET"], ["/download/unknown", "GET"], ["/download/mac", "POST"]]) {
    const request = new Request(`https://ibiscite.org${path}`, { method });
    assert.equal(await worker.fetch(request, env), response);
    assert.equal(env.ASSETS.fetch.mock.calls.at(-1).arguments[0], request);
  }
  assert.equal(load.mock.callCount(), 0);
});
