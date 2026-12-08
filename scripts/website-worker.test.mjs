import assert from "node:assert/strict";
import test from "node:test";
import worker, { dmgFromFeed, macDownload } from "../website/worker.mjs";

const base = "https://github.com/ibiscite/ibis/releases/download/";
const feed = tag => `<rss><channel><item><enclosure url="${base}${tag}/Ibis-macOS-Apple-silicon-1.app.tar.gz" length="1"></enclosure></item></channel></rss>`;

test("the Mac download follows the update feed's release", () => {
  assert.equal(dmgFromFeed(feed("nightly-20261208093000")), `${base}nightly-20261208093000/Ibis-macOS-Apple-silicon.dmg`);
  assert.equal(dmgFromFeed(feed("nightly")), `${base}nightly/Ibis-macOS-Apple-silicon.dmg`);
});

test("an odd or missing feed falls back to the nightly disk image", async () => {
  const fallback = `${base}nightly/Ibis-macOS-Apple-silicon.dmg`;
  assert.equal(dmgFromFeed(feed("v9.9.9")), fallback);
  assert.equal(dmgFromFeed(feed("nightly-1/../../x")), fallback);
  assert.equal(dmgFromFeed(`<enclosure url="https://example.com/ibiscite/ibis/releases/download/nightly-20261208093000/x">`), fallback);
  assert.equal(await macDownload(async () => new Response("", { status: 404 })), fallback);
  assert.equal(await macDownload(async () => { throw new Error("offline"); }), fallback);
});

test("only /download/mac runs code; every other path is a static file", async () => {
  const seen = [];
  const env = { ASSETS: { fetch: request => (seen.push(new URL(request.url).pathname), new Response("page")) } };
  const original = globalThis.fetch;
  globalThis.fetch = async () => new Response(feed("nightly-20261208093000"));
  try {
    const response = await worker.fetch(new Request("https://ibiscite.org/download/mac"), env);
    assert.equal(response.status, 302);
    assert.equal(response.headers.get("location"), `${base}nightly-20261208093000/Ibis-macOS-Apple-silicon.dmg`);
    assert.equal(await (await worker.fetch(new Request("https://ibiscite.org/get/"), env)).text(), "page");
    assert.deepEqual(seen, ["/get/"]);
  } finally {
    globalThis.fetch = original;
  }
});
