// SPDX-License-Identifier: MIT
// An isolated app and the actual Chrome-side RPC sequence.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:http";
import { readFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";
import { setTimeout as pause } from "node:timers/promises";
import { FakeDoc, mountSidebar } from "./fake.mjs";

import { pickerSession } from "../word/scene.mjs";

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
  const env = { ...process.env, IBIS_CONFIG_DIR: root, IBIS_TEST_PROFILE: "1", IBIS_TEST_DOCS: "1", USERPROFILE: root, LOCALAPPDATA: root, XDG_RUNTIME_DIR: root };
  const ibis = process.env.IBIS;
  assert.ok(ibis, "Run cargo test --locked -p ibis --test all -- --exact plugins::google_docs");
  // Own the test daemon so its locks are released before removing the
  // temporary profile on Windows, without waiting for the idle timeout.
  const daemon = spawn(ibis, ["daemon"], { env, stdio: "ignore" });
  let child, lines, listeningAt;
  const serve = () => {
    child = spawn(ibis, ["gdocs", "serve"], { env, stdio: ["pipe", "pipe", "inherit"] });
    lines = createInterface({ input: child.stdout });
    listeningAt = once(lines, "line", { signal: AbortSignal.timeout(10000) });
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
  // The sidebar and bridge still see their normal origins. Send the
  // stand-in browser's requests only to the process we just started.
  let address;
  const http = (path, options) => fetch(address + path, { signal: AbortSignal.timeout(15000), ...options });
  const listening = async () => {
    const [port] = await listeningAt;
    assert.match(port, /^[1-9]\d{0,4}$/);
    address = "http://127.0.0.1:" + port;
    const page = await http("/bridge");
    assert.match(page.headers.get("Content-Security-Policy"), /frame-ancestors 'none'/);
    assert.equal(page.headers.get("Access-Control-Allow-Origin"), null);
    assert.match(await page.text(), /Keep this window open/);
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
  let query = "Lanterns";
  async function choose({token, style}) {
    const post = (method,params,signal) => http("/scene", {
      method:"POST", signal, body:JSON.stringify({method,params}),
      headers: {...headers, Origin:base, "X-Ibis-Sidebar":origin, Authorization:"Bearer " + token},
    });
    const pane = pickerSession(() => ({language:"en-US", summoned:true, presentation:{word_pane:true}}),
      async (method,params) => {
        const reply = await post(method,params);
        if (reply.status === 401) throw Error("connect");
        return (await reply.json()).data;
      }, "offline", {follow:(session,signal) => post("changes",{session},signal)});
    let citation;
    pane.watch({draw() {}, assign() {}, failed:assert.fail, close:() => true,
      write(delivery,begin) { begin(); citation = delivery.word; }});
    try {
      await pane.open();
      const first = await pane.waitFor(() => true);
      await pane.press(first,{touch:"document-style",id:style});
      if (query === null) {
        await pane.press(first,{touch:"button",id:"escape"});
        return {};
      }
      await pane.type(query);
      const result = await pane.waitFor(scene => scene.field.typed === 1 && !scene.searching && scene.main);
      await pane.act(result,{touch:"button",id:result.main});
      assert.ok(citation);
      return {citation};
    } catch (error) {
      if (error.message === "connect") return {error:"connect"};
      throw error;
    } finally { pane.close(); }
  }
  const mount = (storage = kept) => mountSidebar(html, doc, events, (url, options) => {
    assert.ok(url.startsWith(base + "/"));
    const { method, params } = JSON.parse(options.body);
    authorization = options.headers.Authorization;
    traffic.push(method);
    return http(url.slice(base.length), { ...options, headers: { ...options.headers, Origin: origin } });
  }, storage, choose);
  const { elements, main, document } = await mount();
  const { connect, cite, status, citations, bibliography, refresh, style } = elements;
  async function askedTo(what, start, allow) {
    const prompt = once(lines, "line", { signal: AbortSignal.timeout(10000) });
    const result = start();
    const [line] = await Promise.race([prompt, result.then(() => assert.fail(
      what + " finished without asking. " + status.textContent,
    ))]).catch(error => {
      throw new Error(what + " did not ask. " + status.textContent, { cause: error });
    });
    const notice = JSON.parse(line);
    if (start === elements.connect.onclick) {
      const [number] = /\d{4}/.exec(notice.detail);
      assert.ok(elements.status.textContent.includes(number));
    }
    child.stdin.write(JSON.stringify({ id: notice.id, allow }) + "\n");
    return result;
  }
  const answerPairing = (start, allow) => askedTo("Pairing", start, allow);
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
    { method: "picker", params: { session: "unrelated-session-001", frame: { method: "picker/typed", params: { opening: 1, number: 1, text: "Lanterns" } } } },
    { method: "settings/change" }, { method: "read" }, { method: "search" }, { method: "desktop-citation" },
    { method: "fields", params: { app: "word" } },
  ]) {
    const denied = await http("/rpc", { method: "POST", headers: paired, body: JSON.stringify(call) });
    assert.equal(denied.status, 403);
  }
  assert.equal((await post("/scene",{})).status,403);
  const frame = await http("/scene.js");
  assert.ok(frame.ok);
  const source = await frame.text();
  assert.doesNotThrow(() => new Function(source));
  const quiet = traffic.length;
  await pause(325);
  assert.equal(traffic.length, quiet, "idle sidebar sends no refresh requests");
  assert.equal(doc.line.value, "");
  events.length = 0;
  await cite.onclick();
  assert.equal(doc.line.value, "(Vale, 2024)", status.textContent);
  assert.deepEqual(events, ["readDocument", "applyEdits", "readDocument", "findPlain"]);
  const card = citations.children[0].children[1];
  const [page] = card.children.find(el => el.className === "page").children;
  page.value = "7";
  card.oninput();
  await card.children.at(-1).onclick();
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
  await askedTo("Library update", update.onclick, false);
  assert.match(status.textContent, /wasn’t allowed/);
  // Closing the picker leaves the document as it is.
  const before = doc.line.value;
  query = null;
  await cite.onclick();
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
  // While Ibis is closed another program can listen at its port. It answers
  // the sidebar as it likes and learns nothing that opens Ibis later.
  const heard = [];
  const standIn = createServer(async (request, response) => {
    let body = "";
    for await (const part of request) body += part;
    heard.push({ authorization: request.headers.authorization, body });
    const invented = "ab".repeat(32);
    response.writeHead(200, { "Content-Type": "application/json" });
    response.end(JSON.stringify({ ok: true, data: { salt: invented, proof: invented, token: invented, styles: [] } }));
  });
  await once(standIn.listen(0, "127.0.0.1"), "listening");
  address = "http://127.0.0.1:" + standIn.address().port;
  const secret = kept.get("ibis-connection");
  await mount(new Map(kept));
  for (let i = 0; i < 200 && !heard.length; i++) await pause(25);
  await pause(500);
  assert.ok(heard.length);
  standIn.close();
  serve();
  await listening();
  assert.ok(!JSON.stringify(heard).includes(secret), "the key stays in the browser");
  for (const { authorization } of heard) {
    if (!authorization) continue;
    const replayed = await http("/rpc", { method: "POST", headers: { ...headers, Authorization: authorization }, body: '{"method":"styles"}' });
    assert.equal(replayed.status, 401);
  }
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
