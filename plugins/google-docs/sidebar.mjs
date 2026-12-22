// SPDX-License-Identifier: MIT
import { bibliographyEditor, survey, documentOptions, documentStyle, engineCall, run, TimedOut } from "../word/client.mjs";
import { citationValues, pickerSession, pickerEdit } from "../word/session.mjs";
import { googleDocument } from "./gdocs.mjs";

// The build supplies catalogue. All document and library text stays text.
const { language, direction, picker, words, terms } = catalogue;
const get = id => document.getElementById(id);
const query = get("query"), styles = get("style"), main = document.querySelector("main");
document.documentElement.lang = language;
document.documentElement.dir = direction;
for (const el of document.querySelectorAll("[data-word]")) el.textContent = words[el.dataset.word];
query.placeholder = words.searchLibrary;
query.setAttribute("aria-label", words.searchLibrary);
get("results").setAttribute("aria-label", words.references);
const tell = message => { get("status").textContent = message; };
const element = (tag, text) => {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
};
let token, session, state, busy = false, currentStyle;

let composing = false, committed;
function disconnect() {
  token = state = null;
  session?.close();
  session = null;
  composing = false;
  committed = undefined;
  query.value = "";
  query.setAttribute("aria-expanded", "false");
  query.removeAttribute("aria-activedescendant");
  for (const id of ["results", "basket", "preview", "empty", "citations", "entry-editor"]) get(id).replaceChildren();
  main.hidden = true;
  get("connect").hidden = false;
  get("connect").focus();
}

function failed(error) {
  const key = error.message?.replace(/^.*Error: /, "");
  const reason = error.values?.reason?.replace(/(^|-)([a-z])/g, (_, dash, ch) => ch.toUpperCase());
  tell(words["refusal" + reason] || (Object.hasOwn(words, key) && words[key]) || (error.word && error.message) || words.unavailable);
}
async function perform(work) {
  if (busy) return;
  busy = true;
  document.body.setAttribute("aria-busy", "true");
  tell("");
  try { await work(); } catch (error) { failed(error); }
  finally { busy = false; document.body.removeAttribute("aria-busy"); }
}

async function post(path, body, signal) {
  const grant = token;
  const headers = { "Content-Type": "application/json" };
  if (path === "/rpc") headers.Authorization = "Bearer " + token;
  try {
    const response = await fetch("http://127.0.0.1:37478" + path, {
      method: "POST", headers, body: JSON.stringify(body), signal, credentials: "omit", redirect: "error",
    });
    if (grant !== token || response.status === 401 || response.status === 403) throw Error("connect");
    return response;
  } catch (error) {
    if (!signal?.aborted && grant === token) disconnect();
    throw error;
  }
}
async function rpc(method, params, budget) {
  if (!token) throw Error("connect");
  const { answer } = await engineCall(method, params,
    signal => post("/rpc", { method, params }, signal), words.unavailable, budget);
  if (answer.error === "timed-out") throw new TimedOut(words.unavailable);
  if (!answer.ok) throw Object.assign(Error(answer.error === "library" ? "noLibrary" : answer.error), { kind: answer.error });
  return answer.data;
}
const act = intent => session.act(intent).then(render);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

function render(next) {
  state = next;
  const screen = state.screen, list = get("results");
  list.replaceChildren();
  let active = null;
  for (const section of screen.sections) {
    if (!section.rows.length) continue;
    list.append(element("h3", picker[section.kind] || ""));
    for (const row of section.rows) {
      const button = element("button", row.title || words.untitled);
      button.className = "row";
      button.id = "row-" + list.childElementCount;
      button.tabIndex = -1;
      button.setAttribute("role", "option");
      button.setAttribute("aria-selected", String(same(row.id, state.highlight)));
      if (same(row.id, state.highlight)) active = button;
      button.append(element("small", [row.bylines[0] || row.full_byline, ...row.match_reasons].filter(Boolean).join(" · ")));
      button.onmousedown = event => event.preventDefault();
      button.onclick = event => perform(() => event.detail > 1 ? insert(row.id) : act({ intent: "highlight", item: row.id }));
      list.append(button);
    }
  }
  query.setAttribute("aria-expanded", String(list.childElementCount > 0));
  if (active) query.setAttribute("aria-activedescendant", active.id);
  else query.removeAttribute("aria-activedescendant");
  active?.scrollIntoView({ block: "nearest" });
  get("empty").textContent = [screen.empty?.title, screen.empty?.detail].filter(Boolean).join(" ");
  get("basket").replaceChildren(...state.citation.filter(e => e.added).map(({ row, occurrence }) => {
    const chip = element("button", words.remove.replace("{title}", row.title));
    chip.onclick = () => perform(async () => {
      await act({ intent: "remove", item: row.id, occurrence });
      query.focus();
    });
    return chip;
  }));
  get("preview").textContent = [screen.preview?.text || screen.shown_preview?.text,
    ...state.status.map(s => s.text), ...(screen.preview?.warnings ?? []).map(w => w.text),
    screen.notice?.text].filter(Boolean).join("\n");
  if (screen.preview_pending && session?.idle()) act({ intent: "preview" }).catch(failed);
  return next;
}

async function listDocument(result) {
  const doc = googleDocument();
  const snapshot = await doc.read();
  get("import-word").disabled = !!snapshot.prefs;
  get("return-word").hidden = !snapshot.source;
  currentStyle = await documentStyle(doc);
  get("delay-updates").checked = (await documentOptions(doc)).delayUpdates;
  if (currentStyle && ![...styles.options].some(o => o.value === currentStyle)) styles.add(new Option(currentStyle, currentStyle));
  styles.value = currentStyle || styles.value || "apa";
  const { citations: listed, bibliography } = await survey(doc);
  get("edit-bibliography").hidden = !bibliography;
  const rows = get("citations");
  rows.replaceChildren();
  if (!listed.length) rows.append(element("small", words.nothingCited));
  for (const original of listed) {
    rows.append(element("strong", original.text));
    original.items.forEach((item, index) => {
      const pageInput = element("input", "");
      pageInput.placeholder = terms[item.label] || terms.page;
      pageInput.setAttribute("aria-label", pageInput.placeholder);
      pageInput.value = item.locator;
      const save = element("button", words.save);
      save.onclick = () => perform(async () => {
        await command("revise", { original, field: original.id, index,
          locator: pageInput.value.trim() ? { term: item.label, value: pageInput.value.trim() } : null });
        query.focus();
      });
      const line = element("div", "");
      line.className = "page";
      line.append(pageInput, save);
      rows.append(element("small", item.title || words.untitled), line);
    });
  }
  if (!result) return;
  if (result.unresolved) return tell(words.embeddedKept);
  if (result.kept.length) {
    const kept = new Set(result.kept.map(f => f.id));
    const seen = await doc.read();
    tell([words.kept, ...seen.fields.filter(f => kept.has(f.id)).map(f => f.text)].join("\n"));
  } else if (!result.written) tell(words.noUpdates);
}

function write(name, options = {}, beginWrite) {
  return run(name, { defaultStyle: true, style: styles.value, ...options }, googleDocument(undefined, rpc, beginWrite), p => rpc("fields", p));
}
const command = (name, options) => write(name, options).then(listDocument);

async function insert(clicked = null) {
  const seen = clicked ?? (state.query === query.value ? state.highlight : null);
  const next = await act({ intent: "enter", seen, clicked, page: null, run_action: false });
  if (!next.deliver || !next.screen.preview) return;
  const { preview, delivery_plan: plan } = next.screen;
  let result;
  await session.deliver({
    ticket: preview.ticket, content_hash: preview.content_hash,
    intent: { action: "return", shown: plan.action, shown_reason: plan.reason ?? null, refusal: null },
    delivery: crypto.randomUUID().replaceAll("-", ""),
  }, async ({ word }, beginWrite) => {
    if (!word) throw Error("refusalCitation");
    result = await write("insert", citationValues(word), beginWrite);
  });
  // The receipt covers the document write. Reading the sidebar back can fail independently.
  query.value = "";
  query.focus();
  await act({ intent: "start-over" });
  await listDocument(result);
  await act({ intent: "use-format", id: styles.value });
}
async function add() {
  query.value = (await act({ intent: "add" })).query || "";
  query.focus();
}
query.oncompositionstart = () => { composing = true; committed = undefined; };
query.oncompositionend = () => {
  composing = false;
  const turn = query.oninput();
  committed = query.value;
  return turn;
};
query.oninput = event => {
  if (!session || composing || event?.isComposing) return;
  const duplicate = committed === query.value;
  committed = undefined;
  if (duplicate) return;
  const owner = session;
  return owner.type(query.value).then(next => owner === session && render(next), failed);
};
query.onkeydown = event => {
  if (!session || busy || composing || event.isComposing || event.keyCode === 229) return;
  const edit = pickerEdit(event, state?.screen, query.value);
  const down = event.key === "ArrowDown";
  let work;
  if (edit) {
    event.preventDefault();
    if (edit === "disabled" || event.repeat) return;
    if (edit === "add") work = add;
    else {
      query.select();
      work = () => act({ intent: edit });
    }
  } else if (event.key === "Enter" && !event.repeat) work = event.ctrlKey || event.metaKey ? add : insert;
  else if (down || event.key === "ArrowUp") work = () => act({ intent: "move", step: down ? 1 : -1 });
  else if (event.key === "Escape" && query.value) work = () => { query.value = ""; return act({ intent: "clear-search" }); };
  if (work) { event.preventDefault(); return perform(work); }
};
get("insert").onclick = () => perform(insert);
get("add").onclick = () => perform(add);
get("edit-bibliography").onclick = () => perform(async () => {
  const review = await write("review-bibliography");
  if (!review.entries.length) return tell(words.noUpdates);
  const editor = get("entry-editor");
  bibliographyEditor(editor, review, words, values => perform(async () => {
    await command("edit-bibliography", values);
    editor.replaceChildren();
  }));
});
get("refresh-library").onclick = () => perform(() => command("refresh", { currentLibrary: true }));
get("delay-updates").onchange = event => perform(async () => {
  try { await command("document-options", { delayUpdates: event.target.checked }); }
  catch (error) { event.target.checked = !event.target.checked; throw error; }
});
get("refresh").onclick = () => perform(() => command("refresh"));
get("bibliography").onclick = () => perform(() => command("bibliography"));
styles.onchange = () => perform(async () => {
  try {
    if (currentStyle) await command("refresh", { defaultStyle: false });
    await act({ intent: "use-format", id: styles.value });
  } finally {
    if (currentStyle) styles.value = currentStyle;
  }
});

get("import-word").onchange = event => perform(async () => {
  const file = event.target.files[0];
  event.target.value = "";
  if (!file) return;
  if (file.size > 1024 * 1024) throw Error("storage");
  await googleDocument(undefined, rpc).importWord(JSON.parse(await file.text()));
  await listDocument();
  await act({ intent: "use-format", id: styles.value });
});
get("return-word").onclick = () => perform(async () => {
  const snapshot = await googleDocument().read();
  if (!snapshot.source) throw Error("missing");
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([JSON.stringify(snapshot)], { type: "application/json" }));
  link.download = "ibis-word.json";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
});

async function openSidebar() {
  const result = await rpc("styles", { limit: 100 });
  styles.replaceChildren(...result.styles.map(({ title, id }) => new Option(title, id)));
  styles.value = "apa";
  await listDocument();
  // Reconnecting after Ibis restarts also needs a new engine session.
  query.value = "";
  session?.close();
  session = pickerSession(() => ({
    language, rows_first: true, summoned: true, resume: false, presentation: { word_pane: true },
  }), rpc, words.unavailable, {
    suggestions: false,
    follow: (session, signal) => post("/rpc", { method: "changes", params: { session } }, signal),
  });
  session.onLibraryChange(render, error => { disconnect(); failed(error); });
  render(await session.open());
  await act({ intent: "use-format", id: styles.value });
  main.hidden = false;
  get("connect").hidden = true;
  tell("");
  query.focus();
}
get("connect").onclick = () => perform(async () => {
  tell(words.pairing);
  try {
    const reply = await (await post("/pair", {})).json();
    if (!reply.ok) throw Error("connect");
    token = reply.data.token;
    await openSidebar();
  } catch (error) {
    disconnect();
    throw error;
  }
});
