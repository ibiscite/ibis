// SPDX-License-Identifier: MIT
import { mountScene, pickerSession } from "../word/scene.mjs";

// Only the paired parent can open this frame. Nothing it says is a press.
const {language, direction, words} = catalogue;
document.documentElement.lang = language;
document.documentElement.dir = direction;
const popup = parent === window;
const owner = popup ? window.opener : parent;
const root = document.querySelector("main");
const problem = document.querySelector("[role=alert]");
let openingId, active;
function retire() {
  active?.close();
  active = openingId = undefined;
  root.replaceChildren();
  root.hidden = true;
  problem.textContent = "";
}
addEventListener("pagehide", retire);
addEventListener("message", ({source, origin, data}) => {
  if (!owner || source !== owner || !/^https:\/\/[a-z0-9-]+-script\.googleusercontent\.com$/.test(origin)) return;
  if (popup && typeof data?.openPicker === "string") {
    retire();
    openingId = data.openPicker;
    source.postMessage({ibis:"picker", id:openingId, ready:true}, origin);
    return;
  }
  if (popup && active && data?.cancelPicker === openingId) return retire();
  if (active || (popup && (!openingId || openingId !== data?.id))) return;
  if (typeof data?.token !== "string" || typeof data.style !== "string") return;
  root.hidden = false;
  const send = result => {
    if (active === session) source.postMessage({ibis:"picker", id:data.id, ...result}, origin);
  };
  async function post(method, params, signal) {
    const response = await fetch("/scene", {
      method:"POST", mode:"same-origin", redirect:"error", signal,
      headers:{"Content-Type":"application/json", "X-Ibis-Sidebar":origin, Authorization:"Bearer " + data.token},
      body:JSON.stringify({method, params}),
    });
    if (response.status === 401) send({error:"connect"});
    if (!response.ok) throw Error(words.unavailable);
    return response;
  }
  const session = active = pickerSession(() => ({language, summoned:true, presentation:{word_pane:true}}),
    async (method, params) => (await (await post(method, params, AbortSignal.timeout(30000))).json()).data,
    words.unavailable, {follow:(session, signal) => post("changes", {session}, signal)});
  const failed = error => { if (active === session) problem.textContent = error.message; };
  let opening, sent = false;
  const view = mountScene(root, session, catalogue, {
    failed,
    shown(scene) {
      if (opening === scene.opening) return;
      opening = scene.opening;
      if (data.style) void view.press({touch:"document-style",id:data.style});
    },
    write(delivery, begin) {
      if (sent || delivery.action !== "send-to-editor" || !delivery.word) throw Error(words.unavailable);
      begin();
      sent = true;
      return delivery.word;
    },
    written(citation) { send({citation}); },
    close() { if (!sent) send({}); return true; },
  });
  void session.open().catch(failed);
});
if (!popup) parent.postMessage({ibis:"picker", ready:true}, "*");
