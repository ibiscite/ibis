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

test("a paired sidebar searches an isolated library and delivers a real field through loopback", { timeout: 60000 }, async t => {
  const root = mkdtempSync(join(tmpdir(), "ibis-docs-session-"));
  const profile = join(root, process.platform === "darwin" ? "com.ibiscite.ibis.native" : "com.ibiscite.ibis.nightly");
  mkdirSync(profile);
  const bib = join(root, "invented.bib");
  writeFileSync(bib, "@book{vale2024, author={Vale, Avery}, title={Lanterns of the North}, year={2024}}");
  // The Word-only preference must not turn Google Docs fields into plain text.
  writeFileSync(join(profile, "settings.json"), JSON.stringify({ schema_version: 2, library: { bibtex: bib }, word_fields: false }));
  const origin = "https://invented-ibis-" + crypto.randomUUID().slice(0, 8) + ".googleusercontent.com";
  const env = { ...process.env, IBIS_CONFIG_DIR: root, IBIS_TEST_PROFILE: "1", LOCALAPPDATA: root, XDG_RUNTIME_DIR: root };
  const ibis = process.env.IBIS || "ibis";
  // Own the test daemon so its locks are released before removing the
  // temporary profile on Windows, without waiting for the idle timeout.
  const daemon = spawn(ibis, ["daemon"], { env, stdio: "ignore" });
  let child, lines;
  const serve = () => {
    child = spawn(ibis, ["gdocs", "serve", "--origin", origin], { env, stdio: ["pipe", "pipe", "inherit"] });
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
        const reply = await http("/ping", { headers: { Origin: origin } });
        assert.equal(reply.headers.get("Access-Control-Allow-Origin"), origin);
        assert.equal((await reply.json()).data, "pong");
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
  assert.match(preflight.headers.get("Access-Control-Allow-Headers"), /Authorization/);
  const post = (path, body) => http(path, { method: "POST", headers, body: JSON.stringify(body) });
  assert.equal((await post("/rpc", {})).status, 401);
  const wrongOrigin = await http("/pair", {
    method: "POST", headers: { ...headers, Origin: "https://other.googleusercontent.com" }, body: "{}",
  });
  assert.equal(wrongOrigin.status, 403);
  assert.notEqual(wrongOrigin.headers.get("Access-Control-Allow-Origin"), "https://other.googleusercontent.com");
  // Run the bundled event handlers. Chrome supplies Origin, Apps Script
  // serializes arguments/results, and the app answers on its own pipe.
  const output = join(root, "addon");
  execFileSync(process.execPath, [join(import.meta.dirname, "build.mjs"), "en-US", output], { env, stdio: "inherit" });
  const html = readFileSync(join(output, "sidebar.html"), "utf8");
  assert.doesNotMatch(html, /import\("node:/);
  const doc = new FakeDoc("", 0, readFileSync(join(output, "Code.js"), "utf8"));
  let authorization;
  const events = [], sessions = new Set(), traffic = [];
  const kept = new Map();
  const mount = () => mountSidebar(html, doc, events, (url, options) => {
    assert.ok(url.startsWith(base + "/"));
    const { method, params } = JSON.parse(options.body);
    authorization = options.headers.Authorization;
    traffic.push(params?.frame?.params?.intent ?? params?.frame?.method ?? method);
    if (params?.acknowledge) events.push(params.acknowledge);
    if (params?.frame?.method === "picker/delivery-receipt") events.push(params.frame.params.effect.outcome);
    // Count attached sessions. An opening refused with 401 never attaches.
    if (method === "changes") sessions.add(params.session);
    return http(url.slice(base.length), { ...options, headers: { ...options.headers, Origin: origin } });
  }, kept);
  const { elements, main, document } = await mount();
  const { connect, query, results, insert, status, citations, bibliography, refresh, style } = elements;
  async function answerPairing(start, allow) {
    const prompt = once(lines, "line", { signal: AbortSignal.timeout(10000) });
    const paired = start();
    const notice = JSON.parse((await prompt)[0]);
    assert.equal(notice.origin, origin);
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
  assert.equal(sessions.size, 1);
  assert.equal(traffic.filter(method => method === "changes").length, 1);
  assert.equal(document.activeElement, query);
  assert.ok(!events.includes("savePairing") && !events.includes("pairingToken"));
  const paired = { ...headers, Authorization: authorization };
  for (const call of [
    { method: "changes", params: { session: "unrelated-session-001" } },
    { method: "picker", params: { frame: { method: "changes/subscribe", params: { desktop: true } } } },
    { method: "settings/change" }, { method: "read" }, { method: "desktop-citation" },
    { method: "fields", params: { app: "word" } },
    { method: "picker", params: { frame: { method: "library/open", params: {
      presentation: { word_pane: true }, file: bib,
    } } } },
    { method: "picker", params: { frame: { method: "picker/act", params: { intent: "save-pdf-copy" } } } },
    { method: "picker", params: { frame: { method: "picker/act", params: { intent: "row-action", action: "copy-pdf-path" } } } },
  ]) {
    const denied = await http("/rpc", { method: "POST", headers: paired, body: JSON.stringify(call) });
    assert.equal(denied.status, 403);
  }
  const count = traffic.length;
  query.oncompositionstart();
  query.value = "灯";
  await query.oninput({ isComposing: true });
  for (const key of ["ArrowUp", "ArrowDown", "Enter", "Escape"]) {
    await query.onkeydown({ key, preventDefault: assert.fail });
  }
  assert.equal(traffic.length, count);
  assert.equal(query.value, "灯");
  query.value = "Lanterns";
  await query.oncompositionend();
  await query.oninput();
  assert.equal(traffic.slice(count).filter(turn => turn === "type").length, 1);
  // The initial library can finish loading after the first keystroke.
  const found = () => results.children.some(row => row.textContent === "Lanterns of the North");
  for (let i = 0; i < 100 && !found(); i++) await pause(50);
  assert.ok(found(), status.textContent);
  const quiet = traffic.length;
  await pause(325);
  assert.equal(traffic.length, quiet, "idle sidebar sends no refresh requests");
  // The four Enter keys, the same everywhere in Ibis.
  const enter = held => ({ key: "Enter", shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, preventDefault() {}, ...held });
  await query.onkeydown(enter({ metaKey: true }));
  assert.equal(status.textContent, "This reference has no local PDF to open.");
  assert.equal(elements.basket.childElementCount, 0);
  const asked = traffic.length;
  await query.onkeydown(enter({ shiftKey: true, repeat: true }));
  await query.onkeydown(enter({ ctrlKey: true, altKey: true }));
  assert.equal(traffic.length, asked, "a held key or an unknown chord does nothing");
  await query.onkeydown(enter({ shiftKey: true }));
  assert.equal(elements.basket.childElementCount, 1, status.textContent);
  assert.equal(query.value, "");
  await query.onkeydown(enter({ shiftKey: true }));
  assert.equal(elements.basket.childElementCount, 1, "Shift+Enter never removes");
  assert.equal(doc.line.value, "");
  await elements.basket.children[0].onclick();
  assert.equal(elements.basket.childElementCount, 0, status.textContent);
  query.value = "Lanterns";
  await query.oninput();
  const { details, locator, prefix } = elements;
  await query.onkeydown(enter({ altKey: true }));
  assert.equal(details.hidden, false);
  assert.equal(document.activeElement, locator);
  locator.value = "12";
  prefix.value = "see";
  await locator.oninput();
  assert.match(elements.preview.textContent, /see Vale, 2024, p\. 12/);
  await details.onkeydown(enter({ altKey: true }));
  assert.equal(details.hidden, true);
  assert.equal(document.activeElement, query);
  await query.onkeydown(enter({ altKey: true }));
  assert.equal(locator.value, "12", "the details are kept");
  locator.value = prefix.value = "";
  await locator.oninput();
  events.length = 0;
  await details.onkeydown(enter());
  assert.equal(doc.line.value, "(Vale, 2024)", status.textContent);
  assert.equal(details.hidden, true);
  assert.deepEqual(events, ["held", "readDocument", "applyEdits", "word-inserted", "readDocument"]);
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
  // A refused selection keeps the draft. A lost reply after commit must
  // never be described as a definite failure or automatically replayed.
  query.value = "Lanterns";
  await query.oninput();
  doc.offset = null;
  events.length = 0;
  await insert.onclick();
  assert.deepEqual(events, ["held", "readDocument", "write-failed"]);
  assert.equal(query.value, "Lanterns");
  doc.offset = doc.line.value.length;
  doc.loseReply = true;
  events.length = 0;
  await insert.onclick();
  assert.deepEqual(events, ["held", "readDocument", "applyEdits", "unknown"]);
  assert.match(status.textContent, /Check your document/);
  assert.equal(query.value, "Lanterns");
  doc.loseReply = false;
  // A second grant revokes this sidebar's token. Its next connection must
  // open a fresh picker even when the old session still exists.
  const other = await answerPairing(() => post("/pair", {}), true);
  assert.equal(other.status, 200);
  await other.json();
  for (let i = 0; i < 100 && !main.hidden; i++) await pause(25);
  assert.equal(main.hidden, true);
  assert.equal(document.activeElement, connect);
  assert.equal(results.childElementCount, 0);
  assert.equal(connect.hidden, false);
  assert.equal(doc.context.pairingToken, undefined);
  assert.equal(query.value, "");
  await answerPairing(connect.onclick, true);
  assert.equal(main.hidden, false, status.textContent);
  assert.equal(style.value, "chicago-author-date");
  assert.equal(sessions.size, 2);
  const current = { ...headers, Authorization: authorization };
  // Someone else asking and being refused leaves this sidebar connected.
  assert.equal((await answerPairing(() => post("/pair", {}), false)).status, 403);
  assert.equal((await http("/rpc", { method: "POST", headers: current, body: '{"method":"styles"}' })).status, 200);
  // Closing Ibis and the sidebar keeps the connection: neither asks again.
  await stop();
  const away = await mount();
  for (let i = 0; i < 200 && !away.elements.status.textContent; i++) await pause(25);
  assert.equal(away.main.hidden, true);
  assert.equal(kept.size, 1);
  serve();
  await listening();
  lines.once("line", () => assert.fail("asked again"));
  await away.elements.connect.onclick();
  assert.equal(away.main.hidden, false, away.elements.status.textContent);
  assert.ok(!readFileSync(join(profile, "settings.json"), "utf8").includes(kept.values().next().value));
  await away.elements.disconnect.onclick();
  assert.equal(away.main.hidden, true);
  assert.equal(away.elements.connect.hidden, false);
  assert.equal(kept.size, 0);
  const denied = await http("/rpc", { method: "POST", headers: current, body: "{}" });
  assert.equal(denied.status, 401);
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
