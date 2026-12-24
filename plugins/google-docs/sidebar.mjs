// SPDX-License-Identifier: MIT
import { bibliographyEditor, survey, documentOptions, documentStyle, engineCall, run, TimedOut } from "../word/client.mjs";
import { citationValues, pickerSession, resultKey, reviewCitations, showPickerActions, watchQuery } from "../word/session.mjs";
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
get("term").replaceChildren(...catalogue.terms.map(([value, label]) => new Option(label, value)));
get("term").setAttribute("aria-label", words.locator);
const tell = message => { get("status").textContent = message; };
const element = (tag, text) => {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
};
let token, session, state, busy = false, currentStyle, typing = Promise.resolve();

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
  typing = Promise.resolve();
  query.oncompositioncancel();
  query.value = "";
  query.setAttribute("aria-expanded", "false");
  query.removeAttribute("aria-activedescendant");
  showDetails(false);
  for (const id of ["results", "basket", "preview", "empty", "citations", "entry-editor", "style"]) get(id).replaceChildren();
  get("delay-updates").checked = false;
  main.hidden = true;
  get("connect").hidden = false;
  get("connect").focus();
}

function failed(error) {
  if (error.unconfirmed) return tell(picker.unconfirmed);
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
  get("open-pdf").disabled = !opensPdf();
  get("more").disabled = !detailed();
  if (!get("details").hidden) fillDetails();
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
  currentStyle = await documentStyle(doc);
  get("delay-updates").checked = (await documentOptions(doc)).delayUpdates;
  if (currentStyle && ![...styles.options].some(o => o.value === currentStyle)) styles.add(new Option(currentStyle, currentStyle));
  styles.value = currentStyle || styles.value || words.defaultStyle;
  const { citations: listed, bibliography } = await survey(doc);
  get("edit-bibliography").hidden = !bibliography;
  const review = await reviewCitations(listed, rpc);
  const rows = get("citations");
  rows.replaceChildren();
  if (!listed.length) rows.append(element("small", words.nothingCited));
  for (const [at, original] of listed.entries()) {
    rows.append(element("strong", original.text));
    const { issues, actions } = review[at];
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
  if (result.outdated) return tell(words.libraryKept);
  if (result.unresolved) return tell(words.embeddedKept);
  if (result.kept.length) {
    const kept = new Set(result.kept.map(f => f.id));
    const seen = await doc.read();
    tell([words.kept, ...seen.fields.filter(f => kept.has(f.id)).map(f => f.text)].join("\n"));
  } else if (!result.written) tell(words.noUpdates);
}

function write(name, options = {}, beginWrite) {
  return run(name, { defaultStyle: true, style: styles.value, ...options }, googleDocument(undefined, rpc), p => rpc("fields", p), beginWrite);
}
const command = (name, options) => write(name, options).then(listDocument);

/** Whether Ibis has a PDF of the highlighted paper to open. */
function opensPdf() {
  const menu = state.highlight && state.screen.row_menus.find(m => m.items.some(item => same(item, state.highlight)));
  return !!menu?.groups.some(group => group.commands.some(command => command.id === "open-pdf"));
}
/** Opens the PDF on this computer's screen. The sidebar never sees it. */
async function openPdf() {
  await typing;
  if (!state.highlight) return;
  if (!opensPdf()) return tell(words.noPdf);
  const { effect } = render(await session.rowAction(state.revision, state.highlight, "open-pdf"));
  if (effect?.effect !== "open") throw Error("pdfOpenFailed");
}

// The details belong to the highlighted paper, else to the last one added.
const detailed = () => state.citation.find(e => same(e.row.id, state.highlight)) ?? state.citation.at(-1);
const detailFields = ["locator", "term", "prefix", "suffix", "omit-author"].map(get);
const [locator, term, prefix, suffix, omitAuthor] = detailFields;
let filled, unsaved = false, saving = null;
function fillDetails() {
  const entry = detailed();
  if (!entry) return showDetails(false);
  // What the person types stays until another paper is highlighted.
  if (same(filled, entry.row.id)) return;
  filled = entry.row.id;
  const { details } = entry;
  locator.value = details.locator?.value ?? "";
  term.value = details.locator?.term ?? "page";
  prefix.value = details.prefix ?? "";
  suffix.value = details.suffix ?? "";
  omitAuthor.checked = details.form === "year-only";
  locator.setAttribute("aria-label", words.locatorFor.replace("{title}", () => entry.row.title || words.untitled));
}
function showDetails(open) {
  filled = null;
  get("details").hidden = !open;
  get("more").setAttribute("aria-expanded", String(open));
  if (open) fillDetails();
}
async function toggleDetails() {
  await typing;
  const open = get("details").hidden && !!detailed();
  await saving;
  showDetails(open);
  (open ? locator : query).focus();
}
/** Every change shows in the citation at once. One save runs at a time, with the latest text. */
function saveDetails() {
  unsaved = true;
  return saving ??= (async () => {
    try {
      while (unsaved) {
        unsaved = false;
        const entry = state.citation.find(e => same(e.row.id, filled));
        if (!entry) return;
        const value = locator.value.trim();
        await act({ intent: "details", target: entry.edit_target, details: { ...entry.details,
          locator: value ? { term: term.value, value } : null,
          prefix: prefix.value || null, suffix: suffix.value || null,
          form: omitAuthor.checked ? "year-only" : entry.details.form === "year-only" ? null : entry.details.form,
        } });
      }
    } catch (error) { failed(error); }
    finally { saving = null; }
  })();
}

async function insert(clicked = null) {
  await saving;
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
  showDetails(false);
  // The receipt covers the document write. Reading the sidebar back can fail independently.
  query.value = "";
  query.focus();
  await act({ intent: "start-over" });
  await listDocument(result);
  await act({ intent: "use-format", id: styles.value });
  query.focus();
}
async function add() {
  await typing;
  await saving;
  showDetails(false);
  if (get("add").disabled) return query.focus();
  query.value = (await act({ intent: "add" })).query || "";
  query.focus();
}
const composing = watchQuery(query, () => {
  const owner = session;
  return typing = owner?.type(query.value).then(next => owner === session && render(next), failed);
});
/** The four Enter keys, the same everywhere in Ibis. A held key counts once. */
function enterKey(event) {
  event.preventDefault();
  const held = [event.shiftKey, event.ctrlKey || event.metaKey, event.altKey];
  if (event.repeat || held.filter(Boolean).length > 1) return;
  const [adding, opening, details] = held;
  return perform(adding ? add : opening ? openPdf : details ? toggleDetails : insert);
}
query.onkeydown = event => {
  if (busy || !session || composing() || event.isComposing || event.keyCode === 229) return;
  if (event.key === "Enter") return enterKey(event);
  const key = resultKey(event);
  let work;
  if (key?.intent === "move") work = () => act(key);
  else if (key === "clear" && query.value) work = () => { query.value = ""; return act({ intent: "clear-search" }); };
  if (work) { event.preventDefault(); return perform(work); }
};
get("details").onkeydown = event => {
  if (busy || !session || event.isComposing || event.keyCode === 229) return;
  // A menu keeps its own Enter.
  if (event.key === "Enter" && event.target !== term) return enterKey(event);
  if (event.key === "Escape") {
    event.preventDefault();
    return perform(toggleDetails);
  }
};
for (const field of detailFields) field.oninput = saveDetails;
const mac = /Mac/.test(globalThis.navigator?.platform);
for (const [id, macKeys, keys] of [["insert", "↩", "Enter"], ["add", "⇧↩", "Shift+Enter"],
  ["open-pdf", "⌘↩", "Ctrl+Enter"], ["more", "⌥↩", "Alt+Enter"]]) get(id).title = mac ? macKeys : keys;
get("insert").onclick = () => perform(insert);
get("add").onclick = () => perform(add);
get("open-pdf").onclick = () => perform(openPdf);
get("more").onclick = () => perform(toggleDetails);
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
  styles.value = words.defaultStyle;
  await listDocument();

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
