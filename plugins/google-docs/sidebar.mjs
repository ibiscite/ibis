// SPDX-License-Identifier: MIT
import { referenceDetails, bibliographyEditor, survey, unlink, documentOptions, documentStyle, engineCall, isBibliography, leftToSettle, WordActionError, located, run, TimedOut } from "../word/client.mjs";
import { paneCommands, citationValues, reviewCitations } from "../word/session.mjs";
import { citationsSeen, googleDocument, plainCitations, script, titles } from "./gdocs.mjs";

// `ibis gdocs files` supplies catalogue. All document and library text stays text.
const { language, direction, picker, words } = catalogue;
const terms = Object.fromEntries(catalogue.terms);
const get = id => document.getElementById(id);
const styles = get("style"), main = document.querySelector("main");
document.documentElement.lang = language;
document.documentElement.dir = direction;
for (const el of document.querySelectorAll("[data-word]")) el.textContent = words[el.dataset.word];
const say = (message, tone = "") => {
  get("status").textContent = message;
  get("status").setAttribute("data-tone", tone);
};
const tell = message => say(message);
// What stands above the one button while no document is connected.
function start(title, line, number = "", button = words.connect) {
  get("start").hidden = false;
  get("start-title").textContent = title;
  get("start-line").textContent = line;
  get("number").textContent = number;
  get("number").hidden = !number;
  get("connect").textContent = button;
  if (number) document.body.setAttribute("data-waiting", "");
  else document.body.removeAttribute("data-waiting");
}
const element = (tag, text) => {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
};
let key, token, picked, stopPicking, currentStyle, shownTab;

// Ibis keeps this connection until someone disconnects it. The key never leaves
// this browser: Apps Script properties would send it to Google, and another
// program can listen where Ibis does while Ibis is closed. `token` is a pass
// for the Ibis that runs now. A browser that blocks storage asks again each time.
const stored = {
  get(name) { try { return localStorage.getItem(name); } catch { return null; } },
  set(name, value) {
    try { value ? localStorage.setItem(name, value) : localStorage.removeItem(name); return true; }
    catch { return false; }
  },
};
const remembered = {
  get key() { return stored.get("ibis-connection"); },
  set key(value) { stored.set("ibis-connection", value); },
};
// What each of the last documents cited, for text that lost its data when it
// was cut and pasted. It stays in this browser too, until Disconnect.
const seen = {
  all() { try { return JSON.parse(stored.get("ibis-cited")) ?? []; } catch { return []; } },
  of(tab) { return { citations: [], left: [], ...this.all().find(one => one.tab === tab) }; },
  keep(tab, entry) {
    const others = this.all().filter(one => one.tab !== tab);
    const own = entry?.citations.length ? [{ tab, ...entry }] : [];
    // A browser that is out of room keeps this document at least.
    if (!stored.set("ibis-cited", JSON.stringify([...own, ...others].slice(0, 8)))) stored.set("ibis-cited", JSON.stringify(own));
  },
};

// Some browsers won't let Google's page reach this computer. Ibis's own small
// window can, and repeats what this sidebar asks.
const ibis = "http://127.0.0.1:37478";
get("install").href = ibis + "/install";
let bridge;
function openBridge() {
  const opened = window.open(ibis + "/bridge", "ibis-bridge", "popup,width=440,height=640");
  return new Promise((resolve, reject) => {
    const end = settle => { removeEventListener("message", ready); clearTimeout(timer); settle(); };
    const ready = ({ source, origin, data }) => {
      if (source === opened && origin === ibis && data?.ibis === "bridge") end(() => { bridge = opened; resolve(); });
    };
    const timer = setTimeout(() => end(() => reject(Error("unreachable"))), opened ? 10_000 : 0);
    addEventListener("message", ready);
  });
}
function throughBridge(path, { headers, body, signal }) {
  const id = crypto.randomUUID(), owner = bridge;
  return new Promise((resolve, reject) => {
    let answer;
    const end = error => {
      removeEventListener("message", heard);
      signal?.removeEventListener("abort", stop);
      clearInterval(watch);
      if (error) { reject(error); answer?.error(error); }
    };
    const stop = () => { owner.postMessage({ id, stop: true }, ibis); end(new DOMException("", "AbortError")); };
    const heard = ({ source, origin, data }) => {
      if (source !== owner || origin !== ibis || data?.ibis !== id) return;
      if (data.status) resolve(new Response(new ReadableStream({ start(controller) { answer = controller; }, cancel: stop }), { status: data.status }));
      else if (data.bytes) answer.enqueue(data.bytes);
      else if (data.done) { answer.close(); end(); }
      else end(new TypeError("bridge"));
    };
    const watch = setInterval(() => {
      if (!owner.closed) return;
      if (bridge === owner) bridge = null;
      end(new TypeError("bridge"));
    }, 500);
    addEventListener("message", heard);
    if (signal?.aborted) return stop();
    signal?.addEventListener("abort", stop);
    owner.postMessage({ id, path, body, authorization: headers.Authorization }, ibis);
  });
}

function disconnect() {
  key = token = currentStyle = shownTab = null;
  citationCards.clear();
  keepPicked(null);
  for (const id of ["citations", "entry-editor", "adopt", "plain", "unlink-ask", "style"]) get(id).replaceChildren();
  get("delay-updates").checked = false;
  main.hidden = true;
  styleWaits(false);
  get("connect").hidden = false;
  start(words.startTitle, words.startLine);
  get("connect").focus();
}

function failed(error) {
  const tell = message => say(message, "problem");
  if (error.unconfirmed) return tell(picker.unconfirmed);
  if (error.message === "unreachable") {
    // The small window is for a browser that blocks the direct way.
    get("bridge").hidden = false;
    if (main.hidden) start(words.closedTitle, "", "", words.tryAgain);
  }
  const said = error.message?.replace(/^.*Error: /, "");
  const key = said?.endsWith("(unwritten)") ? "unwritten" : said;
  const reason = error.values?.reason?.replace(/(^|-)([a-z])/g, (_, dash, ch) => ch.toUpperCase());
  // The local service's word for a request past its limit.
  if (key === "size") return tell(words.storage);
  const refusal = words["refusal" + reason];
  const { citation } = error.values ?? {};
  tell((refusal && citation ? words.refusalNamed.replace("{message}", () => refusal).replace("{citation}", () => citation) : refusal) || (Object.hasOwn(words, key) && words[key]) || (error.word && error.message) || words.unavailable);
}
const commands = paneCommands(tell, failed);
const perform = work => commands.run(document.body, work);

const hash = async text => [...new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text)))]
  .map(byte => byte.toString(16).padStart(2, "0")).join("");
// Only Ibis can prove that it knows the key's hash. The pass comes from the same
// numbers, and means nothing to the Ibis that starts next.
async function greet(signal) {
  const grant = key, nonce = await hash(crypto.randomUUID() + crypto.randomUUID());
  const forgotten = () => {
    // Disconnected in Ibis: what this browser kept goes too.
    if (remembered.key === grant) { remembered.key = null; stored.set("ibis-cited", null); }
    return Error("connect");
  };
  const response = await send("/hello", { nonce }, {}, signal);
  if (response.status === 401) throw forgotten();
  if (!response.ok) throw Error("unavailable");
  const { salt, proof } = (await response.json()).data;
  const made = `${nonce}${salt}${await hash(grant)}`;
  if (proof !== await hash("ibis app " + made)) throw forgotten();
  const pass = await hash("ibis sidebar " + made);
  if (grant !== key) throw Error("connect");
  token = pass;
}
async function send(path, body, headers, signal) {
  const options = { method: "POST", headers: { "Content-Type": "application/json", ...headers }, body: JSON.stringify(body), signal };
  try { return await (bridge ? throughBridge(path, options) : fetch(ibis + path, { ...options, credentials: "omit", redirect: "error" })); }
  catch (error) { throw error.name === "TypeError" && !signal?.aborted ? Error("unreachable") : error; }
}
async function post(path, body, signal) {
  const grant = key;
  const ask = () => send(path, body, path === "/rpc" ? { Authorization: "Bearer " + token } : {}, signal);
  if (path === "/rpc" && !token) throw Error("connect");
  try {
    let response = await ask();
    // Ibis did nothing yet. It may have started again since the last pass.
    if (path === "/rpc" && response.status === 401 && grant === key) {
      await greet(signal);
      response = await ask();
    }
    if (grant !== key || response.status === 401 || response.status === 403) throw Error("connect");
    return response;
  } catch (error) {
    if (!signal?.aborted && grant === key) disconnect();
    throw error;
  }
}
async function rpc(method, params, budget) {
  const grant = key;
  if (!token) throw Error("connect");
  const { answer } = await engineCall(method, params,
    signal => post("/rpc", { method, params }, signal), words.unavailable, budget);
  if (grant !== key) throw Error("connect");
  if (answer.error === "timed-out") throw new TimedOut(words.unavailable);
  if (!answer.ok) throw Object.assign(Error(answer.error === "library" ? "noLibrary" : answer.error), { kind: answer.error });
  return answer.data;
}
// The tab's citations that are plain text now, beside what Ibis reads in it.
async function plainText(doc) {
  const snapshot = await doc.held();
  const tab = `${snapshot.id} ${snapshot.tab}`;
  const { citations, left } = seen.of(tab);
  const known = citationsSeen(snapshot, citations);
  const spots = known.length ? await script("findPlain", snapshot, [...new Set(known.map(({ text }) => text))]) : [];
  // Null: somebody typed in the meantime. The next look finds them.
  const { plain, lost } = plainCitations(snapshot, known, (spots ?? []).filter(spot => !left.includes(place(spot))));
  return { snapshot, tab, known, left, plain, lost };
}
const place = ({ text, around }) => JSON.stringify([text, around]);

/** Offer them. The words alone prove nothing, so each waits for a person. */
async function listPlain(doc, late = () => false) {
  const { snapshot, tab, known, left, plain, lost } = await plainText(doc);
  if (late()) return;
  seen.keep(tab, { citations: known, left });
  const list = get("plain");
  list.replaceChildren(...plain.flatMap(spot => {
    const [before, after] = spot.around;
    const repair = element("button", words.repair), leave = element("button", words.leaveText);
    repair.onclick = () => perform(() => repairPlain([spot], snapshot));
    leave.onclick = () => perform(async () => {
      const live = known.filter(({ id }) => id !== spot.id);
      seen.keep(tab, { citations: live, left: [...left, place(spot)].slice(-200) });
      await listDocument();
    });
    const actions = element("div", "");
    actions.className = "actions";
    actions.append(repair, leave);
    return [element("strong", spot.text), ...titles(spot).map(title => element("small", title)), element("small", `… ${before}${spot.text}${after} …`.replace(/\s+/g, " ")), actions];
  }), ...(lost.length ? [element("small", words.lost.replace("{citations}", () => lost.map(({ text }) => text).join(" · ")))] : []));
  get("repair-all").hidden = plain.length < 2;
  get("repair-all").onclick = () => perform(() => repairPlain(plain, snapshot));
  get("plain-area").hidden = !plain.length && !lost.length;
}
async function repairPlain(chosen, shown) {
  const adopted = [], doc = googleDocument(undefined, rpc, adopted, shown);
  const exact = spot => JSON.stringify([place(spot), spot.segment, spot.from, spot.code]);
  const wanted = new Set(chosen.map(exact));
  // Only what the person saw, and only where it still stands.
  adopted.push(...(await plainText(doc)).plain.filter(spot => wanted.has(exact(spot))));
  if (adopted.length !== chosen.length) throw new WordActionError("actionDocumentChanged");
  await listDocument(await write("refresh", {}, doc), doc);
}

// Google Docs tells a sidebar nothing about what a person types. Look again
// when they come back to the list, without a word and never during a command.
let listed, looking = false;
let citationCards = new Map();
const listing = ({ id, tab, prefs, fields }) => JSON.stringify([id, tab, prefs, fields.map(f => [f.id, f.code, f.text, f.held])]);
async function lookAgain() {
  // A page, a pending style or a command can arrive while Docs is answering.
  const started = commands.revision;
  const late = () => commands.busy || started !== commands.revision || main.hidden || !get("use-style").hidden;
  if (looking || late()) return;
  looking = true;
  try {
    const doc = googleDocument(), now = await doc.held();
    if (late()) return;
    if (listing(now) === listed) await listPlain(doc, late);
    else await listDocument(null, doc, late);
  } catch { /* The next command says what is wrong. */ }
  finally { looking = false; }
}
addEventListener("focus", lookAgain);
document.documentElement.onmouseenter = lookAgain;

// What stands in the way of writing a citation again, by its id.
const held = fields => id => ({
  suggestion: words.heldSuggestion, link: words.heldLink, break: words.heldBreak, object: words.heldObject, split: words.heldSplit,
})[fields.find(f => f.id === id)?.held] ?? words.heldSplit;

async function listDocument(result, doc = googleDocument(), late) {
  const shown = await doc.held();
  // What is chosen in this list is for the tab it lists.
  const tab = { id: shown.id, tab: shown.tab };
  const change = (name, options) => command(name, options, tab);
  const surveyed = await survey(doc);
  const { citations, bibliography } = surveyed;
  const settings = await reviewCitations("google-docs", surveyed, rpc);
  const why = held(shown.fields);
  const sameTab = shownTab?.id === tab.id && shownTab.tab === tab.tab;
  const entries = new Map(citations.map((original, at) => {
    const review = settings.fields[at];
    const reason = review.issues.includes("held") ? why(original.id) : "";
    const key = JSON.stringify([original.text, original.note, original.held, review, reason]);
    return [original.id, { original, review, reason, key }];
  }));
  // A passive refresh can replace other cards while someone edits a page.
  // If the edited field itself changed, leave the draft until they act on it.
  const heldBack = () => late && (late() || [...citationCards].some(
    ([id, card]) => card.hasDraft() && (!sameTab || !sameCard(card, entries.get(id))),
  ));
  if (heldBack()) return;
  await listPlain(doc, heldBack).catch(() => { if (!heldBack()) get("plain-area").hidden = true; });
  if (heldBack()) return;
  get("import-word").disabled = !!shown.prefs;
  get("return-word").hidden = !shown.source;
  get("style-comments").textContent = citations.length ? words.styleComments : "";
  shownTab = tab;
  currentStyle = documentStyle(settings) || words.defaultStyle;
  get("delay-updates").checked = documentOptions(settings).delayUpdates;
  if (currentStyle && ![...styles.options].some(o => o.value === currentStyle)) styles.add(new Option(currentStyle, currentStyle));
  styles.value = currentStyle;
  styleWaits(false);
  get("edit-bibliography").hidden = !bibliography;
  get("bibliography").hidden = !!bibliography;
  const listHeld = settings.list?.issues.includes("held");
  const edited = settings.list?.issues.length && !listHeld ? element("button", words.restore) : null;
  if (edited) edited.onclick = () => perform(() => change("restore", { field: bibliography, original: surveyed.list }));
  get("list-edited").replaceChildren(...(edited ? [element("small", words.listEdited), edited]
    : listHeld ? [element("small", why(bibliography))] : []));
  get("unlink").hidden = get("download").hidden = !citations.length && !bibliography;
  listed = listing(shown);
  showCitations(entries, change, tab, sameTab);
  if (!result) return;
  const left = new Set(result.kept.map(f => f.id));
  const texts = left.size ? shown.fields.filter(f => left.has(f.id) && !isBibliography(f)) : [];
  const stay = new Set(result.kept.filter(({ reason }) => reason === "held").map(f => f.id));
  const settle = leftToSettle(result, {
    edited: () => [words.kept, ...texts.filter(f => !stay.has(f.id)).map(f => f.text)].join("\n"),
    held: () => texts.filter(f => stay.has(f.id)).map(f => `${f.text}: ${why(f.id)}`).join("\n"),
    list: () => words.listEdited, library: () => words.libraryKept,
  });
  if (result.unresolved) settle.push(words.notUpdated);
  if (settle.length) tell([...new Set(settle)].join("\n"));
  else if (!result.written) tell(words.noUpdates);
}

const sameCard = (card, entry) => card && entry && card.code === entry.original.code && card.key === entry.key;

function showCitations(entries, change, tab, sameTab) {
  const rows = get("citations");
  let focus;
  const cards = new Map([...entries].map(([id, entry]) => {
    const previous = sameTab ? citationCards.get(id) : null;
    if (sameCard(previous, entry)) return [id, previous];
    const card = citationCard(entry, change, tab);
    if (previous?.node.open) card.node.open = true;
    if (previous?.node.contains(document.activeElement)) focus = card.node.children[0];
    return [id, card];
  }));
  const nodes = [...cards.values()].map(card => card.node);
  if (!nodes.length) nodes.push(element("small", words.nothingCited));
  const keep = new Set(nodes);
  for (const row of [...rows.children]) if (!keep.has(row)) rows.removeChild(row);
  nodes.forEach((row, index) => {
    const current = rows.children[index];
    if (current !== row) rows.insertBefore(row, current ?? null);
  });
  citationCards = cards;
  focus?.focus({ preventScroll: true });
}

function citationCard({ original, review: { issues, actions }, reason, key }, change, tab) {
  // Closed, the list reads like the text. One that needs a look is open.
  const node = element("details", ""), body = element("div", "");
  const inputs = [];
  node.className = "citation";
  body.className = "body";
  node.append(element("summary", original.text), body);
  node.open = !!(issues.length || actions.length || original.damaged);
  if (issues.length) body.append(element("small", issues.map(id => id === "held" ? reason : words[id]).join(" · ")));
  for (const action of actions) {
    const choice = element("button", words[action]);
    choice.onclick = () => perform(() => change(action, { field: original.id, original }));
    body.append(choice);
  }
  if (original.damaged) body.append(element("small", words.broken));
  if (!original.damaged && !original.held) original.items.forEach((item, index) => {
    const pageInput = element("input", "");
    const { locator } = referenceDetails(item, terms);
    const term = locator?.term ?? "page";
    pageInput.placeholder = terms[term];
    pageInput.setAttribute("aria-label", words.locatorFor.replace("{title}", () => item.title || words.untitled));
    const saved = pageInput.value = locator?.value ?? "";
    const line = element("div", "");
    line.className = "page";
    const choose = element("button", words.chooseAgain);
    choose.onclick = () => perform(() => chooseAgain(original, index, tab));
    inputs.push({ pageInput, choose, saved, term });
    line.append(pageInput, choose);
    body.append(element("small", item.title || words.untitled), line);
  });
  const hasDraft = () => inputs.some(({ pageInput, saved }) => pageInput.value.trim() !== saved);
  if (inputs.length) {
    const save = element("button", words.save);
    save.disabled = true;
    body.oninput = () => {
      const dirty = hasDraft();
      save.disabled = !dirty;
      for (const { choose } of inputs) choose.disabled = dirty;
    };
    save.onclick = () => {
      if (!hasDraft()) return;
      const edits = inputs.map(({ pageInput, saved, term }) => {
        const value = pageInput.value.trim();
        if (value === saved) return undefined;
        return value ? { term, value } : null;
      });
      return perform(() => change("revise", { original, field: original.id, references: located(original, edits) }));
    };
    body.append(save);
  }
  return { node, key, code: original.code, hasDraft };
}

// Ibis says each step of a change to the document.
const steps = message => rpc("edit", message);
const inTab = (shown = shownTab) => googleDocument(undefined, rpc, [], shown);
function write(name, options, doc, beginWrite) {
  return run(name, { defaultStyle: true, style: currentStyle || words.defaultStyle, ...options }, doc, steps, beginWrite);
}
async function command(name, options, shown) {
  const doc = inTab(shown);
  await listDocument(await write(name, options, doc), doc);
}

// Only Ibis can see the library. This document's script receives a single
// choice from its own frame, never search terms, rows, presses or settings.
async function pick() {
  // Nothing opens at that address before it proves again that it is Ibis.
  try { await greet(); } catch (error) { disconnect(); throw error; }
  const host = get("picker");
  const popup = bridge;
  const frame = popup ? null : document.createElement("iframe");
  const id = crypto.randomUUID();
  get("cancel").hidden = false;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => finish({error:"unreachable"}), 15000);
    const watch = popup && setInterval(() => {
      if (popup.closed) { bridge = null; finish({error:"unreachable"}); }
    }, 500);
    let started = false, ended = false;
    function finish({citation, error}) {
      if (ended) return;
      ended = true;
      clearTimeout(timer);
      if (watch) clearInterval(watch);
      if (popup && !popup.closed) popup.postMessage({cancelPicker:id}, ibis);
      removeEventListener("message", heard);
      host.replaceChildren();
      get("cancel").hidden = true;
      stopPicking = null;
      if (error === "connect") disconnect();
      if (error) reject(Error(error));
      else resolve(citation);
    }
    function heard({source, origin, data}) {
      if (origin !== ibis || source !== (popup || frame.contentWindow) || data?.ibis !== "picker") return;
      if (popup && data.id !== id) return;
      if (data.ready && !started) {
        started = true;
        clearTimeout(timer);
        if (frame) frame.focus();
        source.postMessage({id, token, style: currentStyle || words.defaultStyle}, ibis);
      } else if (started && !data.ready) finish(data);
    }
    stopPicking = () => finish({});
    addEventListener("message", heard);
    if (popup) {
      popup.focus();
      popup.postMessage({openPicker:id}, ibis);
    } else {
      frame.title = words.cite;
      frame.src = ibis + "/scene";
      // Typing goes to the search at once. The page can't reach into the frame.
      frame.onload = () => frame.focus();
      host.replaceChildren(frame);
    }
  });
}
// A citation that didn't go in, for a cursor in the wrong place, needs no second search.
function keepPicked(offer) {
  picked = offer;
  get("again").hidden = !offer;
}
async function cite() {
  keepPicked(null);
  // The citation goes where the cursor is now, not where it is after the pick.
  const doc = inTab();
  const { id, tab } = await doc.held();
  const citation = await pick();
  tell("");
  if (citation) await insert({ citation, target: { id, tab } }, doc);
}
// The person says anew which paper stands in this place. A page and words
// around the same one stay.
async function chooseAgain(original, index, shown) {
  const citation = await pick();
  tell("");
  if (!citation) return;
  const { uri, prefix, suffix, suppressAuthor } = original.items[index];
  const { locator } = referenceDetails(original.items[index], terms);
  const chosen = citation.references.map(reference => ({ new: reference.identity !== uri ? reference : { ...reference,
    locator: reference.locator ?? locator,
    prefix: reference.prefix || prefix, suffix: reference.suffix || suffix,
    suppress_author: reference.suppress_author || suppressAuthor } }));
  await command("revise", { original, field: original.id, references: original.items.flatMap((_, at) =>
    at === index ? chosen : [{ kept: { index: at, was: {}, now: {} } }]) }, shown);
}
async function insert(offer, doc = inTab(offer.target)) {
  keepPicked(null);
  let begun = false, result;
  try {
    const { resolvedReferences } = citationValues(offer.citation);
    result = await write("insert", { resolvedReferences }, doc, () => {
      begun = true;
      return () => { begun = false; };
    });
  } catch (error) {
    // Once Google has the change, only its answer proves what happened.
    // Unless it says itself that the citation isn't in.
    if (begun && !/(\(unwritten\)|blankNotes|stripped|nothingCited|actionDocumentChanged)$/.test(error.message)) throw Object.assign(error, { unconfirmed: true });
    if (token) keepPicked(offer);
    throw error;
  }
  // The citation is in, whatever happens here: saying it failed would have it cited twice.
  await listDocument(result, doc).catch(() => {});
}
get("cite").onclick = () => perform(cite);
get("again").onclick = () => perform(() => insert(picked));
get("cancel").onclick = () => stopPicking?.();
get("edit-bibliography").onclick = () => perform(async () => {
  const doc = inTab(), shown = await doc.held();
  const review = await write("review-bibliography", {}, doc);
  if (review.listKept) return tell(words.listEdited);
  if (!review.entries.length) return tell(words.noUpdates);
  const editor = get("entry-editor");
  bibliographyEditor(editor, review, words, values => perform(async () => {
    await command("edit-bibliography", values, shown);
    editor.replaceChildren();
  }));
});
get("refresh-library").onclick = () => perform(async () => {
  // Ibis asks there before a document gets more of the library, and waits for the answer.
  tell(words.answer);
  try { await command("refresh", { currentLibrary: true }); }
  finally { if (get("status").textContent === words.answer) tell(""); }
});
get("delay-updates").onchange = event => perform(async () => {
  try { await command("document-options", { delayUpdates: event.target.checked }); }
  catch (error) { event.target.checked = !event.target.checked; throw error; }
});
get("undo-change").onclick = () => perform(() => command("undo"));
get("refresh").onclick = () => perform(() => command("refresh"));
get("bibliography").onclick = () => perform(() => command("bibliography"));
// A list changes at each letter and arrow, before the person has settled on a
// style. Only a choice with the mouse, or with Return, changes the document at
// once. Any other waits for the button.
let byKey = false;
function styleWaits(waits) {
  get("use-style").hidden = !waits;
  if (waits) tell(words.styleWaits);
  else if (get("status").textContent === words.styleWaits) tell("");
}
styles.onpointerdown = () => { byKey = false; };
styles.onkeydown = event => {
  const waits = !get("use-style").hidden;
  byKey = event.key !== "Enter";
  if (!waits || !["Enter", "Escape"].includes(event.key)) return;
  event.preventDefault();
  if (event.key === "Enter") return useStyle();
  styles.value = currentStyle;
  styleWaits(false);
};
styles.onchange = () => {
  if (!byKey) return useStyle();
  styleWaits(styles.value !== (currentStyle || words.defaultStyle));
};
get("use-style").onclick = () => { styles.focus(); return useStyle(); };
const useStyle = () => perform(async () => {
  try {
    if (shownTab) {
      const doc = inTab(shownTab);
      const result = await write("refresh", { style: styles.value, defaultStyle: false }, doc);
      await listDocument(result, doc);
      if (result.unprinted && !result.kept.length) tell(words.unprinted);
    }
  } finally {
    if (currentStyle) styles.value = currentStyle;
    styleWaits(false);
  }
});

get("import-word").onchange = event => perform(async () => {
  const file = event.target.files[0];
  event.target.value = "";
  if (!file) return;
  if (file.size > 1024 * 1024) throw Error("storage");
  const snapshot = JSON.parse(await file.text());
  const doc = inTab();
  const load = async (adopt, sure) => {
    try { await doc.importWord(snapshot, adopt, sure); }
    catch (error) {
      if (error.values?.reason === "zotero-confirmation") {
        return confirm(get("adopt"), words.adoptZotero, words.adoptConfirm, () => load(true, sure));
      }
      if (!error.unsure) throw error;
      const places = error.unsure.map(said => `… ${said} …`.replace(/\s+/g, " "));
      return confirm(get("adopt"), [words.importCheck, ...places].join("\n"), words.importConfirm, () => load(adopt, true));
    }
    await listDocument();
  };
  await load(false, false);
});
function confirm(place, question, answer, work) {
  const yes = element("button", answer), no = element("button", words.cancel);
  yes.onclick = () => perform(async () => { place.replaceChildren(); await work(); });
  no.onclick = () => place.replaceChildren();
  place.replaceChildren(element("small", question), yes, no);
  no.focus();
}
get("unlink").onclick = () => perform(async () => {
  // The question is about the tab as it is now, and so is the answer.
  const doc = inTab(), { id, tab } = await doc.held();
  confirm(get("unlink-ask"), words.unlinkBody, words.unlinkConfirm, async () => {
    await unlink(doc, steps);
    // They are plain text because the person asked for it.
    seen.keep(`${id} ${tab}`, null);
    await listDocument();
    tell(words.unlinked);
  });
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

  main.hidden = false;
  document.body.removeAttribute("data-waiting");
  get("start").hidden = get("connect").hidden = get("bridge").hidden = true;
  tell("");
  if (damaged) failed(damaged);
  get("cite").focus();
}
// Use the connection Ibis remembers. Ask only when it knows none.
async function connectToIbis() {
  if (key = remembered.key) {
    try { await greet(); return await openSidebar(); }
    catch (error) { disconnect(); if (remembered.key) throw error; }
  }
  // Ibis shows the same number, so nobody allows another page by mistake.
  const code = String(crypto.getRandomValues(new Uint16Array(1))[0] % 10_000).padStart(4, "0");
  start(words.pairingTitle, words.pairing, code);
  tell(`${words.pairing} ${code}`);
  try {
    const answer = await post("/pair", { code }).catch(error => { throw error.message === "connect" ? Error("denied") : error; });
    const reply = await answer.json();
    if (!reply.ok) throw Error("denied");
    remembered.key = key = reply.data.token;
    await greet();
    await openSidebar();
  } catch (error) {
    disconnect();
    throw error;
  }
}
get("connect").onclick = () => perform(connectToIbis);
get("bridge").onclick = () => perform(async () => {
  await openBridge();
  await connectToIbis();
});
get("disconnect").onclick = () => perform(async () => {
  try { await rpc("disconnect", {}); }
  finally { remembered.key = null; stored.set("ibis-cited", null); disconnect(); }
});
start(words.startTitle, words.startLine);
if (remembered.key) get("connect").onclick();
