// SPDX-License-Identifier: MIT
// An isolated app and the actual Chrome-side RPC sequence. Needs port 37478 free.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { readFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";
import { setTimeout as pause } from "node:timers/promises";
import vm from "node:vm";
import { FakeDoc } from "./fake.mjs";

test("a paired sidebar searches an isolated library and delivers a real field through loopback", { timeout: 60000 }, async t => {
  const root = mkdtempSync(join(tmpdir(), "ibis-docs-session-"));
  const profile = join(root, process.platform === "darwin" ? "com.ibiscite.ibis.native" : "com.ibiscite.ibis.nightly");
  mkdirSync(profile);
  const bib = join(root, "invented.bib");
  writeFileSync(bib, "@book{vale2024, author={Vale, Avery}, title={Lanterns of the North}, year={2024}}");
  writeFileSync(join(profile, "settings.json"), JSON.stringify({ schema_version: 2, library: { bibtex: bib } }));
  const origin = "https://invented-ibis-" + crypto.randomUUID().slice(0, 8) + ".googleusercontent.com";
  const child = spawn(process.env.IBIS || "ibis", ["gdocs", "serve", "--origin", origin], {
    env: { ...process.env, IBIS_CONFIG_DIR: root, IBIS_TEST_PROFILE: "1" }, stdio: ["pipe", "pipe", "inherit"],
  });
  const lines = createInterface({ input: child.stdout });
  t.after(async () => {
    lines.close();
    if (child.exitCode == null) {
      const exited = once(child, "exit");
      child.stdin.end();
      await exited;
    }
    rmSync(root, { recursive: true, force: true, maxRetries: 5 });
  });
  const base = "http://127.0.0.1:37478";
  const http = (path, options) => fetch(base + path, { signal: AbortSignal.timeout(15000), ...options });
  for (let attempt = 0; ; attempt++) {
    try {
      const reply = await http("/ping", { headers: { Origin: origin } });
      assert.equal(reply.headers.get("Access-Control-Allow-Origin"), origin);
      assert.equal((await reply.json()).data, "pong");
      break;
    } catch (error) {
      if (child.exitCode != null || attempt > 60 || error.name !== "TypeError") throw error;
      await pause(100);
    }
  }
  const headers = { Origin: origin, "Content-Type": "application/json" };
  const preflight = await http("/rpc", { method: "OPTIONS", headers: { Origin: origin, "Access-Control-Request-Method": "POST" } });
  assert.equal(preflight.status, 200);
  assert.match(preflight.headers.get("Access-Control-Allow-Headers"), /Authorization/);
  const post = (path, body) => http(path, { method: "POST", headers, body: JSON.stringify(body) });
  assert.equal((await post("/rpc", {})).status, 401);
  // Run the bundled event handlers. Chrome supplies Origin, Apps Script
  // serializes arguments/results, and the app answers on its own pipe.
  const output = join(root, "addon");
  execFileSync(process.execPath, [join(import.meta.dirname, "build.mjs"), "en-US", output], {
    env: { ...process.env, IBIS_CONFIG_DIR: root, IBIS_TEST_PROFILE: "1" },
  });
  const html = readFileSync(join(output, "sidebar.html"), "utf8");
  const doc = new FakeDoc("", 0, readFileSync(join(output, "Code.js"), "utf8"));
  const script = {
    withSuccessHandler(resolve) {
      return { withFailureHandler(reject) {
        return new Proxy({}, { get: (_, name) => (...args) => {
          try { resolve(structuredClone(doc.context[name](...structuredClone(args)))); }
          catch (error) { reject(error); }
        } });
      } };
    },
  };
  class Element {
    value = "";
    children = [];
    get options() { return this.children; }
    get childElementCount() { return this.children.length; }
    append(...items) { this.children.push(...items); }
    replaceChildren(...items) { this.children = items; }
    setAttribute(name, value) { this[name] = value; }
    removeAttribute(name) { delete this[name]; }
    focus() {}
    scrollIntoView() {}
  }
  const elements = Object.fromEntries([...html.matchAll(/ id="(\w+)"/g)].map(([, id]) => [id, new Element()]));
  const main = { hidden: true };
  const document = {
    documentElement: {}, body: new Element(), getElementById: id => elements[id],
    createElement: () => new Element(), querySelector: () => main, querySelectorAll: () => [],
  };
  await vm.runInNewContext(html.split('<script type="module">')[1].split("</script>")[0], {
    document, google: { script: { run: script } }, crypto,
    Option: class { constructor(title, value) { this.title = title; this.value = value; } },
    fetch: (url, options) => {
      assert.ok(url.startsWith(base + "/"));
      return http(url.slice(base.length), { ...options, headers: { ...options.headers, Origin: origin } });
    },
  });
  const { connect, query, results, insert, status, citations, bibliography, refresh, style } = elements;
  const prompt = once(lines, "line", { signal: AbortSignal.timeout(10000) });
  const paired = connect.onclick();
  const notice = JSON.parse((await prompt)[0]);
  assert.equal(notice.origin, origin);
  child.stdin.write(JSON.stringify({ id: notice.id, allow: true }) + "\n");
  await paired;
  assert.equal(main.hidden, false, status.textContent);
  assert.equal(style.value, "apa");
  query.value = "Lanterns";
  await query.oninput();
  assert.ok(results.children.some(row => row.textContent === "Lanterns of the North"), status.textContent);
  await insert.onclick();
  assert.equal(doc.line.value, "(Vale, 2024)", status.textContent);
  const [page, save] = citations.children.find(el => el.className === "page").children;
  page.value = "7";
  await save.onclick();
  assert.equal(doc.line.value, "(Vale, 2024, p. 7)", status.textContent);
  doc.at(doc.line, doc.line.value.length);
  await bibliography.onclick();
  assert.ok(doc.named.has("ibis_bibl"), status.textContent);
  await refresh.onclick();
  assert.equal(status.textContent, "No updates needed.");
  assert.ok(style.options.some(option => option.value === "chicago-author-date"));
  style.value = "chicago-author-date";
  await style.onchange();
  assert.equal(doc.line.value, "(Vale 2024, 7)", status.textContent);
});

test("standalone ping answers the two exact spike origins on loopback", { timeout: 20000 }, async t => {
  const sidebar = "https://test-" + crypto.randomUUID() + ".googleusercontent.com";
  const server = spawn(process.execPath, [join(import.meta.dirname, "spike/ping.mjs"), sidebar], { stdio: "inherit" });
  t.after(async () => {
    if (server.exitCode != null) return;
    const exited = once(server, "exit");
    server.kill();
    await exited;
  });
  const ping = origin => fetch("http://127.0.0.1:37478/ping", { headers: { Origin: origin }, signal: AbortSignal.timeout(3000) });
  for (let attempt = 0; ; attempt++) {
    try {
      const direct = await ping(sidebar);
      assert.equal(direct.status, 200);
      assert.equal(direct.headers.get("Access-Control-Allow-Origin"), sidebar);
      assert.equal(await direct.text(), "pong");
      break;
    } catch (error) {
      if (server.exitCode != null || attempt > 60 || error.name !== "TypeError") throw error;
      await pause(100);
    }
  }
  const popup = await ping("https://ibiscite.org");
  assert.equal(popup.headers.get("Access-Control-Allow-Origin"), "https://ibiscite.org");
  assert.equal(await popup.text(), "pong");
  for (const other of ["null", "https://another.googleusercontent.com"]) {
    const denied = await ping(other);
    assert.equal(denied.status, 403);
    assert.equal(denied.headers.get("Access-Control-Allow-Origin"), null);
  }
});
