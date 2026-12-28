// SPDX-License-Identifier: MIT
import { bibliographyEditor, survey, documentOptions, documentStyle, engineCall, isBibliography, leftToSettle, located, run, TimedOut } from "../word/client.mjs";
import { NothingAdded, citationValues, pickerSession, addsReference, resultKey, reviewCitations, showPickerActions, watchQuery } from "../word/session.mjs";
import { googleDocument } from "./gdocs.mjs";

// The build supplies catalogue. All document and library text stays text.
const { language, direction, picker, words } = catalogue;
const terms = Object.fromEntries(catalogue.terms);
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

// Ibis keeps this connection until someone disconnects it. The key stays in
// this browser: Apps Script properties would send it to Google. A browser
// that blocks storage asks again each time.
const remembered = {
  get key() { try { return localStorage.getItem("ibis-connection"); } catch { return null; } },
  set key(value) {
    try { value ? localStorage.setItem("ibis-connection", value) : localStorage.removeItem("ibis-connection"); }
    catch { /* asks again next time */ }
  },
};

function disconnect() {
  token = state = currentStyle = null;
  session?.close();
  session = null;
  query.oncompositioncancel();
  query.value = "";
  query.setAttribute("aria-expanded", "false");
  query.removeAttribute("aria-activedescendant");
  for (const id of ["results", "basket", "preview", "empty", "citations", "entry-editor", "adopt", "style"]) get(id).replaceChildren();
  get("delay-updates").checked = false;
  main.hidden = true;
  get("connect").hidden = false;
  get("connect").focus();
}

function failed(error) {
  if (error.unconfirmed) return tell(picker.unconfirmed);
  if (error instanceof NothingAdded) return tell(words.nothingAdded);
  const key = error.message?.replace(/^.*Error: /, "");
  const reason = error.values?.reason?.replace(/(^|-)([a-z])/g, (_, dash, ch) => ch.toUpperCase());
  // The local service's word for a request past its limit.
  if (key === "size") return tell(words.storage);
  const refusal = words["refusal" + reason];
  const { citation } = error.values ?? {};
  tell((refusal && citation ? words.refusalNamed.replace("{message}", () => refusal).replace("{citation}", () => citation) : refusal) || (Object.hasOwn(words, key) && words[key]) || (error.word && error.message) || words.unavailable);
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
  if (path === "/rpc") {
    if (!token) throw Error("connect");
    headers.Authorization = "Bearer " + token;
  }
  try {
    const response = await fetch("http://127.0.0.1:37478" + path, {
      method: "POST", headers, body: JSON.stringify(body), signal, credentials: "omit", redirect: "error",
    });
    // Only this answer means that Ibis no longer knows the key.
    if (response.status === 401 && remembered.key === grant) remembered.key = null;
    if (grant !== token || response.status === 401 || response.status === 403) throw Error("connect");
    return response;
  } catch (error) {
    if (!signal?.aborted && grant === token && (error.message === "connect" || body.method !== "changes")) disconnect();
    throw error;
  }
}
async function rpc(method, params, budget) {
  const grant = token;
  if (!token) throw Error("connect");
  const { answer } = await engineCall(method, params,
    signal => post("/rpc", { method, params }, signal), words.unavailable, budget);
  if (grant !== token) throw Error("connect");
  if (answer.error === "timed-out") throw new TimedOut(words.unavailable);
  if (!answer.ok) throw Object.assign(Error(answer.error === "library" ? "noLibrary" : answer.error), { kind: answer.error });
  return answer.data;
}
const act = intent => session.act(intent).then(render);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

function render(next) {
  if (!token) return next;
  state = next;
  const screen = state.screen, list = get("results");
  showPickerActions(screen, get("insert"), get("add"));
  list.replaceChildren();
  let active = null;
  for (const section of screen.sections) {
    if (!section.rows.length) continue;
    const heading = element("h3", picker[section.kind] || "");
    heading.setAttribute("role", "presentation");
    list.append(heading);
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
    const chip = element("button", words.remove.replace("{title}", () => row.title || words.untitled));
    chip.onclick = () => perform(async () => {
      await act({ intent: "remove", item: row.id, occurrence });
      query.focus();
    });
    return chip;
  }));
  get("preview").textContent = [screen.preview?.text || screen.shown_preview?.text,
    ...state.status.map(s => s.text), ...(screen.preview?.warnings ?? []).map(w => w.text),
    screen.notice?.text].filter(Boolean).join("\n");
  return next;
}

async function listDocument(result) {
  const doc = googleDocument();
  const snapshot = await doc.read();
  get("import-word").disabled = !!snapshot.prefs;
  get("return-word").hidden = !snapshot.source;
  const surveyed = await survey(doc);
  const { citations: listed, bibliography } = surveyed;
  const settings = await reviewCitations("google-docs", surveyed, rpc);
  currentStyle = documentStyle(settings);
  get("delay-updates").checked = documentOptions(settings).delayUpdates;
  if (currentStyle && ![...styles.options].some(o => o.value === currentStyle)) styles.add(new Option(currentStyle, currentStyle));
  styles.value = currentStyle || styles.value || words.defaultStyle;
  get("edit-bibliography").hidden = !bibliography;
  const edited = settings.list?.issues.length ? element("button", words.restore) : null;
  if (edited) edited.onclick = () => perform(() => command("restore", { field: bibliography, original: surveyed.list }));
  get("list-edited").replaceChildren(...(edited ? [element("small", words.listEdited), edited] : []));
  const rows = get("citations");
  rows.replaceChildren();
  if (!listed.length) rows.append(element("small", words.nothingCited));
  for (const [at, original] of listed.entries()) {
    rows.append(element("strong", original.text));
    const { issues, actions } = settings.fields[at];
    if (issues.length) rows.append(element("small", issues.map(id => words[id]).join(" · ")));
    for (const action of actions) {
      const choice = element("button", words[action]);
      choice.onclick = () => perform(() => command(action, { field: original.id, original }));
      rows.append(choice);
    }
    original.items.forEach((item, index) => {
      const pageInput = element("input", "");
      pageInput.placeholder = terms[item.label] || terms.page;
      pageInput.setAttribute("aria-label", words.locatorFor.replace("{title}", () => item.title || words.untitled));
      pageInput.value = item.locator;
      const save = element("button", words.save);
      save.onclick = () => perform(async () => {
        await command("revise", { original, field: original.id, references: located(original, index,
          pageInput.value.trim() ? { term: item.label, value: pageInput.value.trim() } : null) });
        query.focus();
      });
      const line = element("div", "");
      line.className = "page";
      line.append(pageInput, save);
      rows.append(element("small", item.title || words.untitled), line);
    });
  }
  if (!result) return;
  const left = new Set(result.kept.map(f => f.id));
  const texts = left.size ? (await doc.read()).fields.filter(f => left.has(f.id) && !isBibliography(f)).map(f => f.text) : [];
  const named = () => [words.kept, ...texts].join("\n");
  const settle = leftToSettle(result, {
    edited: named, held: named, list: () => words.listEdited, library: () => words.libraryKept,
  });
  if (settle.length) tell(settle.join("\n"));
  else if (!result.written) tell(words.noUpdates);
}

function write(name, options = {}, beginWrite) {
  return run(name, { defaultStyle: true, style: styles.value, ...options }, googleDocument(undefined, rpc), p => rpc("fields", p), beginWrite);
}
const command = (name, options) => write(name, options).then(listDocument);

async function insert(clicked = null) {
  const seen = clicked ?? (state.query === query.value ? state.highlight : null);
  const next = await act({ intent: "enter", seen, shown: state.revision, clicked, page: null, run_action: false });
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
  // The citation is in, whatever happens here: saying it failed would have it cited twice.
  await listDocument(result).catch(() => {});
  await act({ intent: "use-format", id: styles.value });
  query.focus();
}
async function add() {
  query.value = (await act({ intent: "add" })).query || "";
  query.focus();
}
const composing = watchQuery(query, () => {
  const owner = session;
  return owner?.type(query.value).then(next => owner === session && render(next), failed);
});
query.onkeydown = event => {
  // Command+Enter and Ctrl+Enter open the paper elsewhere in Ibis. They never add here.
  if (["open", "nothing"].includes(resultKey(event))) return event.preventDefault();
  if (busy || !session || composing() || event.isComposing || event.keyCode === 229 || (event.key === "Enter" && event.repeat)) return;
  const key = resultKey(event, state?.revision);
  let work;
  if (addsReference(event, state?.screen)) {
    event.preventDefault();
    if (event.repeat || get("add").disabled) return;
    work = add;
  } else if (key === "choose") work = insert;
  else if (key?.intent === "move") work = () => act(key);
  else if (key === "clear" && query.value) work = () => { query.value = ""; return act({ intent: "clear-search" }); };
  if (work) { event.preventDefault(); return perform(work); }
};
get("insert").onclick = () => perform(insert);
get("add").onclick = () => perform(add);
get("edit-bibliography").onclick = () => perform(async () => {
  const review = await write("review-bibliography");
  if (review.listKept) return tell(words.listEdited);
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
    if (currentStyle) {
      const result = await write("refresh", { defaultStyle: false });
      await listDocument(result);
      if (result.unprinted && !result.kept.length) tell(words.unprinted);
    }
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
  const snapshot = JSON.parse(await file.text());
  const load = async adopt => {
    await googleDocument(undefined, rpc).importWord(snapshot, adopt);
    await listDocument();
    await act({ intent: "use-format", id: styles.value });
  };
  try { await load(false); }
  catch (error) {
    if (error.values?.reason !== "zotero-confirmation") throw error;
    const yes = element("button", words.adoptConfirm), no = element("button", words.cancel);
    yes.onclick = () => perform(async () => { get("adopt").replaceChildren(); await load(true); });
    no.onclick = () => get("adopt").replaceChildren();
    get("adopt").replaceChildren(element("small", words.adoptZotero), yes, no);
    yes.focus();
  }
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
  // Every style, the common ones first. The menu finds one by its first letters.
  const result = await rpc("styles", { limit: 20_000 });
  styles.replaceChildren(...result.styles.map(({ title, id }) => new Option(title, id)));
  styles.value = words.defaultStyle;
  // One damaged citation is named, and the rest of the sidebar still works.
  const damaged = await listDocument().then(() => null, error => error);
  if (!token) throw damaged;

  session = pickerSession(() => ({
    language, rows_first: true, summoned: true, resume: false, presentation: { word_pane: true },
  }), rpc, words.unavailable, {
    suggestions: false,
    follow: async (session, signal) => {
      const paired = token;
      const response = await post("/rpc", { method: "changes", params: { session } }, signal);
      if (response.status === 401 && !signal.aborted && paired === token) disconnect();
      return response;
    },
  });
  session.onLibraryChange(render, async error => {
    // A broken stream can reopen on the next turn. A revoked grant cannot.
    const owner = session;
    try { await rpc("styles", { limit: 1 }); }
    catch { if (owner === session) disconnect(); }
    failed(error);
  });
  render(await session.open());
  await act({ intent: "use-format", id: styles.value });
  main.hidden = false;
  get("connect").hidden = true;
  tell("");
  if (damaged) failed(damaged);
  query.focus();
}
// Use the connection Ibis remembers. Ask only when it knows none.
async function connectToIbis() {
  if (token = remembered.key) {
    try { return await openSidebar(); }
    catch (error) { disconnect(); if (remembered.key) throw error; }
  }
  tell(words.pairing);
  try {
    const reply = await (await post("/pair", {})).json();
    if (!reply.ok) throw Error("connect");
    remembered.key = token = reply.data.token;
    await openSidebar();
  } catch (error) {
    disconnect();
    throw error;
  }
}
get("connect").onclick = () => perform(connectToIbis);
get("disconnect").onclick = () => perform(async () => {
  try { await rpc("disconnect", {}); }
  finally { remembered.key = null; disconnect(); }
});
if (remembered.key) get("connect").onclick();
