// SPDX-License-Identifier: MIT
import { citations, documentStyle, run } from "../word/client.mjs";
import { pickerSession, matchesChord } from "../word/session.mjs";
import { googleDocument, script } from "./gdocs.mjs";

// The build supplies catalogue. All document and library text stays text.
const { language, direction, picker, words, terms } = catalogue;
const get = id => document.getElementById(id);
const query = get("query"), styles = get("style"), main = document.querySelector("main");
document.documentElement.lang = language;
document.documentElement.dir = direction;
for (const el of document.querySelectorAll("[data-word]")) el.textContent = words[el.dataset.word];
query.placeholder = words.searchLibrary;
query.setAttribute("aria-label", words.searchLibrary);
const tell = message => { get("status").textContent = message; };
const element = (tag, text) => {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
};
let token, state, busy = false, currentStyle;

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

async function post(path, body) {
  const headers = { "Content-Type": "application/json" };
  if (path === "/rpc") headers.Authorization = "Bearer " + token;
  const response = await fetch("http://127.0.0.1:37478" + path, {
    method: "POST", headers, body: JSON.stringify(body), credentials: "omit", redirect: "error",
  });
  if (response.status === 401) {
    main.hidden = true;
    get("connect").hidden = false;
    token = null;
    throw Error("connect");
  }
  const reply = await response.json();
  if (!reply.ok) throw Object.assign(Error(reply.error), { kind: reply.error });
  return reply.data;
}
const rpc = (method, params) => post("/rpc", { method, params });
const session = pickerSession(() => ({
  language, rows_first: true, summoned: true, resume: false, presentation: { word_pane: true },
}), rpc, words.unavailable);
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
  query.ariaActiveDescendantElement = active;
  active?.scrollIntoView({ block: "nearest" });
  get("empty").textContent = [screen.empty?.title, screen.empty?.detail].filter(Boolean).join(" ");
  get("basket").replaceChildren(...state.citation.filter(e => e.added).map(({ row, occurrence }) => {
    const chip = element("button", row.title + " ×");
    chip.setAttribute("aria-label", words.remove.replace("{title}", row.title));
    chip.onclick = () => perform(() => act({ intent: "remove", item: row.id, occurrence }));
    return chip;
  }));
  get("preview").textContent = [screen.preview?.text || screen.shown_preview?.text,
    ...state.status.map(s => s.text), screen.notice?.text].filter(Boolean).join("\n");
  if (screen.preview_pending && session.idle()) act({ intent: "preview" }).catch(failed);
  return next;
}

async function listDocument() {
  const doc = googleDocument();
  currentStyle = await documentStyle(doc);
  if (currentStyle && ![...styles.options].some(o => o.value === currentStyle)) styles.add(new Option(currentStyle, currentStyle));
  styles.value = currentStyle || styles.value || "apa";
  const listed = await citations(doc);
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
      save.onclick = () => perform(() => command("revise", { original, field: original.id, index,
        locator: pageInput.value.trim() ? { term: item.label, value: pageInput.value.trim() } : null }));
      const line = element("div", "");
      line.className = "page";
      line.append(pageInput, save);
      rows.append(element("small", item.title || words.untitled), line);
    });
  }
}

async function command(name, options = {}) {
  const result = await run(name, { defaultStyle: true, style: styles.value, ...options }, googleDocument(), p => rpc("fields", p));
  await listDocument();
  if (result.kept.length) {
    const kept = new Set(result.kept.map(f => f.id));
    const seen = await googleDocument().read();
    tell([words.kept, ...seen.fields.filter(f => kept.has(f.id)).map(f => f.text)].join("\n"));
  } else if (!result.written) tell(words.noUpdates);
}

async function insert(clicked = null) {
  const seen = clicked ?? (state.query === query.value ? state.highlight : null);
  const next = await act({ intent: "enter", seen, clicked, page: null, run_action: false });
  if (!next.deliver || !next.screen.preview) return;
  const { preview, delivery_plan: plan } = next.screen;
  await session.deliver({
    ticket: preview.ticket, content_hash: preview.content_hash,
    intent: { action: "return", shown: plan.action, shown_reason: plan.reason ?? null, refusal: null },
    delivery: crypto.randomUUID().replaceAll("-", ""),
  }, async ({ word }) => {
    if (!word) throw Error("refusalCitation");
    await command("insert", {
      style: word.style,
      references: word.references.map(({ item, record, locator, prefix, suffix, suppress_author }) =>
        ({ id: item, record, locator, prefix, suffix, suppressAuthor: suppress_author })),
    });
  });
  query.value = "";
  await act({ intent: "start-over" });
  await act({ intent: "use-format", id: styles.value });
}
async function add() {
  query.value = (await act({ intent: "add" })).query || "";
  query.focus();
}
query.oninput = () => session.type(query.value).then(render, failed);
query.onkeydown = event => {
  if (busy || event.isComposing) return;
  const chord = state?.screen.typed_add;
  const down = event.key === "ArrowDown";
  let work;
  if (event.key === "Enter") work = event.ctrlKey || event.metaKey ? add : insert;
  else if (query.value.trim() && matchesChord(event, chord)) work = add;
  else if (down || event.key === "ArrowUp") work = () => act({ intent: "move", step: down ? 1 : -1 });
  else if (event.key === "Escape" && query.value) work = () => { query.value = ""; return act({ intent: "clear-search" }); };
  if (work) { event.preventDefault(); perform(work); }
};
get("insert").onclick = () => perform(insert);
get("add").onclick = () => perform(add);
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

async function openSidebar() {
  const result = await rpc("styles", { limit: 100 });
  styles.replaceChildren(...result.styles.map(({ title, id }) => new Option(title, id)));
  styles.value = "apa";
  await listDocument();
  render(await session.open());
  await act({ intent: "use-format", id: styles.value });
  main.hidden = false;
  get("connect").hidden = true;
  tell("");
  query.focus();
}
get("connect").onclick = () => perform(async () => {
  tell(words.pairing);
  token = (await post("/pair", {})).token;
  await script("savePairing", token);
  await openSidebar();
});
perform(async () => {
  token = await script("pairingToken");
  if (token) await openSidebar();
});
