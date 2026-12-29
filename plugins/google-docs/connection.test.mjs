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
import { FakeDoc, mountSidebar } from "./fake.mjs";

/** The part of the desktop app that shows the picker when a document asks. */
async function openDesktop(ibis, env) {
  const child = spawn(ibis, ["__picker_daemon"], { env, stdio: ["pipe", "pipe", "inherit"] });
  const waiting = [], frames = [];
  let bytes = Buffer.alloc(0);
  child.stdout.on("data", chunk => {
    bytes = Buffer.concat([bytes, chunk]);
    for (let head; (head = bytes.indexOf("\r\n\r\n")) >= 0;) {
      const from = head + 4, to = from + Number(/Content-Length: (\d+)/i.exec(bytes.subarray(0, head))[1]);
      if (bytes.length < to) break;
      frames.push(JSON.parse(bytes.subarray(from, to)));
      bytes = bytes.subarray(to);
    }
    for (const look of [...waiting]) look();
  });
  const next = wanted => new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error(`no such frame: ${wanted} in ${JSON.stringify(frames.map(f => [f.id, f.method, f.params?.event]))}`.slice(0, 900))), 20000);
    const look = () => {
      const at = frames.findIndex(wanted);
      if (at < 0) return;
      clearTimeout(timer);
      waiting.splice(waiting.indexOf(look), 1);
      resolve(frames.splice(at, 1)[0]);
    };
    waiting.push(look);
    look();
  });
  let last = 0;
  const send = value => {
    const body = JSON.stringify(value);
    child.stdin.write(`Content-Length: ${Buffer.byteLength(body)}\r\n\r\n${body}`);
  };
  const call = async (method, params) => {
    const id = ++last;
    send({ jsonrpc: "2.0", id, method, params });
    const reply = await next(frame => frame.id === id);
    assert.ok(reply.result, JSON.stringify(reply));
    return reply.result;
  };
  await call("changes/subscribe", { desktop: true });
  return {
    async pick(query) {
      const { params } = await next(({ params }) => params?.event?.kind === "editor" && params.event.request);
      const opened = await call("library/open", { language: "en-US", editor: params.event.request });
      if (query === null) { await call("picker/act", { intent: "dismiss" }); return; }
      if (opened.libraries?.[0]?.condition === "loading") await next(frame => frame.params?.event?.kind === "opened");
      const { screen } = await call("picker/act", { intent: "type", query });
      assert.ok(screen.preview, JSON.stringify(screen).slice(0, 600));
      const grant = await call("picker/deliver", {
        ticket: screen.preview.ticket, content_hash: screen.preview.content_hash,
        intent: { action: "return", shown: "send-to-editor" }, delivery: crypto.randomUUID().replaceAll("-", ""),
      });
      assert.equal(grant.word, null, "the records go to the document only");
      const id = last;
      send("written");
      const done = await next(frame => frame.id === id);
      assert.equal(done.result, true, JSON.stringify(done));
      return grant.plan;
    },
    close() { child.stdin.end(); },
  };
}

test("a paper picked in Ibis becomes a real field, and the sidebar reaches nothing else", { timeout: 60000 }, async t => {
  const root = mkdtempSync(join(tmpdir(), "ibis-docs-session-"));
  const profile = join(root, process.platform === "darwin" ? "com.ibiscite.ibis.native" : "com.ibiscite.ibis.nightly");
  writeFileSync(join(root, ".ibis-test-profile"), "", { flag: "wx" });
  mkdirSync(profile);
  const bib = join(root, "invented.bib");
  writeFileSync(bib, "@book{vale2024, author={Vale, Avery}, title={Lanterns of the North}, year={2024}}");
  // The Word-only preference must not turn Google Docs fields into plain text.
  writeFileSync(join(profile, "settings.json"), JSON.stringify({ schema_version: 2, library: { bibtex: bib }, word_fields: false, google_docs: {} }));
  const origin = "https://n-invented" + crypto.randomUUID().slice(0, 8) + "-0lu-script.googleusercontent.com";
  const env = { ...process.env, IBIS_CONFIG_DIR: root, IBIS_TEST_PROFILE: "1", USERPROFILE: root, LOCALAPPDATA: root, XDG_RUNTIME_DIR: root };
  const ibis = process.env.IBIS;
  assert.ok(ibis, "Run cargo test --locked -p ibis --test all -- --exact plugins::google_docs");
  // Own the test daemon so its locks are released before removing the
  // temporary profile on Windows, without waiting for the idle timeout.
  const daemon = spawn(ibis, ["daemon"], { env, stdio: "ignore" });
  let child, lines;
  const serve = () => {
    child = spawn(ibis, ["gdocs", "serve"], { env, stdio: ["pipe", "pipe", "inherit"] });
    lines = createInterface({ input: child.stdout });
  };
  const stop = async () => {
    lines.close();
    if (child.exitCode != null) return;
    const exited = once(child, "exit");
    child.stdin.end();
    await exited;
  };
  serve();
  t.after(async () => {
    await stop();
    if (daemon.exitCode == null && daemon.signalCode == null) {
      const exited = once(daemon, "exit");
      daemon.kill();
      await exited;
    }
    rmSync(root, { recursive: true, force: true, maxRetries: 5 });
  });
  const base = "http://127.0.0.1:37478";
  const http = (path, options) => fetch(base + path, { signal: AbortSignal.timeout(15000), ...options });
  const listening = async () => {
    for (let attempt = 0; ; attempt++) {
      try {
        const page = await http("/bridge");
        assert.match(page.headers.get("Content-Security-Policy"), /frame-ancestors 'none'/);
        assert.equal(page.headers.get("Access-Control-Allow-Origin"), null);
        assert.match(await page.text(), /Keep this window open/);
        return;
      } catch (error) {
        if (child.exitCode != null || attempt > 60 || error.name !== "TypeError") throw error;
        await pause(100);
      }
    }
  };
  await listening();
  const headers = { Origin: origin, "Content-Type": "application/json" };
  const preflight = await http("/rpc", { method: "OPTIONS", headers: { Origin: origin, "Access-Control-Request-Method": "POST" } });
  assert.equal(preflight.status, 200);
  assert.equal(preflight.headers.get("Access-Control-Allow-Origin"), origin);
  assert.match(preflight.headers.get("Access-Control-Allow-Headers"), /Authorization/);
  const post = (path, body) => http(path, { method: "POST", headers, body: JSON.stringify(body) });
  assert.equal((await post("/rpc", {})).status, 401);
  const wrongOrigin = await http("/pair", {
    method: "POST", headers: { ...headers, Origin: "https://other.googleusercontent.com" }, body: '{"code":"4821"}',
  });
  assert.equal(wrongOrigin.status, 403);
  assert.equal(wrongOrigin.headers.get("Access-Control-Allow-Origin"), null);
  // Run the bundled event handlers. Chrome supplies Origin, Apps Script
  // serializes arguments/results, and the app answers on its own pipe.
  const output = join(root, "addon");
  execFileSync(ibis, ["gdocs", "files", output, "--language", "en-US"], { env });
  const html = readFileSync(join(output, "sidebar.html"), "utf8");
  assert.doesNotMatch(html, /import\("node:/);
  const doc = new FakeDoc("", 0, readFileSync(join(output, "Code.gs"), "utf8"));
  let authorization;
  const events = [], traffic = [];
  const kept = new Map();
  const mount = () => mountSidebar(html, doc, events, (url, options) => {
    assert.ok(url.startsWith(base + "/"));
    const { method, params } = JSON.parse(options.body);
    authorization = options.headers.Authorization;
    traffic.push(params?.ask?.ask ?? method);
    return http(url.slice(base.length), { ...options, headers: { ...options.headers, Origin: origin } });
  }, kept);
  const { elements, main, document } = await mount();
  const { connect, cite, status, citations, bibliography, refresh, style } = elements;
  async function answerPairing(start, allow) {
    const prompt = once(lines, "line", { signal: AbortSignal.timeout(10000) });
    const paired = start();
    const notice = JSON.parse((await prompt)[0]);
    const [number] = /\d{4}/.exec(notice.detail);
    if (start === elements.connect.onclick) assert.ok(elements.status.textContent.includes(number));
    child.stdin.write(JSON.stringify({ id: notice.id, allow }) + "\n");
    return paired;
  }
  await answerPairing(connect.onclick, false);
  assert.equal(authorization, undefined);
  assert.equal(document.activeElement, connect);
  assert.equal(main.hidden, true);
  await answerPairing(connect.onclick, true);
  assert.equal(main.hidden, false, status.textContent);
  assert.equal(style.value, "apa");
  assert.equal(document.activeElement, cite);
  assert.ok(!events.includes("savePairing") && !events.includes("pairingToken"));
  const paired = { ...headers, Authorization: authorization };
  // Someone who changed the document's script gets no further than this.
  for (const call of [
    { method: "changes", params: { session: "unrelated-session-001" } },
    { method: "picker", params: { session: "unrelated-session-001", frame: { method: "library/open", params: { presentation: { word_pane: true } } } } },
    { method: "picker", params: { session: "unrelated-session-001", frame: { method: "picker/act", params: { intent: "type", query: "Lanterns" } } } },
    { method: "settings/change" }, { method: "read" }, { method: "search" }, { method: "desktop-citation" },
    { method: "fields", params: { app: "word" } },
  ]) {
    const denied = await http("/rpc", { method: "POST", headers: paired, body: JSON.stringify(call) });
    assert.equal(denied.status, 403);
  }
  // With no window of Ibis to pick in, nothing waits.
  await cite.onclick();
  assert.match(status.textContent, /Open Ibis/);
  const quiet = traffic.length;
  await pause(325);
  assert.equal(traffic.length, quiet, "idle sidebar sends no refresh requests");
  const desktop = await openDesktop(ibis, env);
  t.after(() => desktop.close());
  assert.equal(doc.line.value, "");
  events.length = 0;
  const citing = cite.onclick();
  const plan = await desktop.pick("Lanterns");
  await citing;
  assert.equal(plan.title, "Insert in Google Docs");
  assert.equal(doc.line.value, "(Vale, 2024)", status.textContent);
  assert.deepEqual(events, ["readDocument", "applyEdits", "readDocument", "findPlain"]);
  const [page, save] = citations.children.find(el => el.className === "page").children;
  page.value = "7";
  await save.onclick();
  assert.equal(doc.line.value, "(Vale, 2024, p. 7)", status.textContent);
  doc.offset = doc.line.value.length;
  await bibliography.onclick();
  assert.ok(doc.context.readDocument().fields.some(f => f.id === "bibl"), status.textContent);
  await refresh.onclick();
  assert.equal(status.textContent, "No updates needed.");
  assert.ok(style.options.some(option => option.value === "chicago-author-date"));
  style.value = "chicago-author-date";
  await style.onchange();
  assert.equal(doc.line.value, "(Vale 2024, 7)", status.textContent);
  // The library's current details need a yes in Ibis each time.
  const { "refresh-library": update } = elements;
  const asked = once(lines, "line", { signal: AbortSignal.timeout(10000) });
  const updating = update.onclick();
  child.stdin.write(JSON.stringify({ id: JSON.parse((await asked)[0]).id, allow: false }) + "\n");
  await updating;
  assert.match(status.textContent, /wasn’t allowed/);
  // Closing the picker leaves the document as it is.
  const before = doc.line.value, leaving = cite.onclick();
  await desktop.pick(null);
  await leaving;
  assert.equal(doc.line.value, before);
  // A second grant revokes this sidebar's token, at its next request.
  const other = await answerPairing(() => post("/pair", { code: "4821" }), true);
  assert.equal(other.status, 200);
  await other.json();
  await cite.onclick();
  assert.equal(main.hidden, true);
  assert.equal(document.activeElement, connect);
  assert.equal(connect.hidden, false);
  assert.equal(doc.context.pairingToken, undefined);
  await answerPairing(connect.onclick, true);
  assert.equal(main.hidden, false, status.textContent);
  assert.equal(style.value, "chicago-author-date");
  const current = { ...headers, Authorization: authorization };
  // Someone else asking and being refused leaves this sidebar connected.
  assert.equal((await answerPairing(() => post("/pair", { code: "4821" }), false)).status, 403);
  assert.equal((await http("/rpc", { method: "POST", headers: current, body: '{"method":"styles"}' })).status, 200);
  // Closing Ibis and the sidebar keeps the connection: neither asks again.
  await stop();
  const away = await mount();
  for (let i = 0; i < 200 && !away.elements.status.textContent; i++) await pause(25);
  assert.equal(away.main.hidden, true);
  assert.ok(kept.has("ibis-connection"));
  serve();
  await listening();
  lines.once("line", () => assert.fail("asked again"));
  await away.elements.connect.onclick();
  assert.equal(away.main.hidden, false, away.elements.status.textContent);
  assert.ok(!readFileSync(join(profile, "settings.json"), "utf8").includes(kept.get("ibis-connection")));
  await away.elements.disconnect.onclick();
  assert.equal(away.main.hidden, true);
  assert.equal(away.elements.connect.hidden, false);
  assert.equal(kept.size, 0);
  const denied = await http("/rpc", { method: "POST", headers: current, body: "{}" });
  assert.equal(denied.status, 401);
});
