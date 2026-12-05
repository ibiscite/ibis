// SPDX-License-Identifier: MIT
import { citations, citeClues, findClues, run } from "./client.mjs";
import { document as wordDocument } from "./office.mjs";

async function rpc(method, params) {
  const response = await fetch("/rpc", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ method, params }),
  });
  const answer = await response.json();
  if (!answer.ok) throw new Error("Ibis could not answer. Check that ibis word serve is running.");
  return answer.data;
}

function recordLabel(title, authors = [], year) {
  return [title || "Untitled reference", authors.join(", "), year].filter(Boolean).join(" · ");
}

async function search(query) {
  const { hits } = await rpc("search", { query, limit: 20 });
  return hits.filter(({ item }) => item.object.kind === "record").map(({ item }) => {
    const { csl, id } = item.object.data;
    const authors = (csl.author ?? []).map((author) => author.literal || author.family || author.given).filter(Boolean);
    return { id, label: recordLabel(csl.title, authors, csl.issued?.["date-parts"]?.[0]?.[0]) };
  });
}

function option(page, label, value) {
  const element = page.createElement("option");
  element.textContent = label;
  element.value = value;
  return element;
}

function options(page, select, entries, empty) {
  select.replaceChildren(option(page, empty, ""), ...entries.map((label, index) => option(page, label, index)));
}

export function mountPane(page, office, word, host, platform) {
  const get = (id) => page.getElementById(id);
  const controls = get("controls");
  const status = get("status");
  if (host !== office.HostType.Word || ![office.PlatformType.PC, office.PlatformType.Mac].includes(platform)
    || !office.context.requirements.isSetSupported("WordApi", "1.5")) {
    status.textContent = "Ibis needs desktop Word on Mac or Windows with WordApi 1.5.";
    return;
  }
  const withWord = (callback) => word.run((context) => callback(wordDocument(context)));
  const fields = (params) => rpc("fields", params);
  const add = get("add").elements;
  const edit = get("edit").elements;
  const citationSelect = get("citations");
  const clueList = get("clues");
  let found = null;
  let listed = [];
  let addResults = [];
  let replacements = [];
  let choices = [];
  const newStyle = () => add.style.value.trim() || "apa";
  const task = (callback) => async (event) => {
    event?.preventDefault();
    controls.disabled = true;
    status.textContent = "";
    try {
      await callback(event);
    } catch (error) {
      status.textContent = error.message || "Word could not finish this action.";
    } finally {
      controls.disabled = false;
    }
  };

  const selectedCitation = () => citationSelect.value === "" ? null : listed[Number(citationSelect.value)];
  function showEntry() {
    const entry = selectedCitation()?.items[Number(edit.entry.value)];
    edit.page.value = entry?.label === "page" ? entry.locator : "";
    edit.query.value = "";
    options(page, edit.replacement, [], "Keep reference");
    replacements = [];
  }
  function showCitation() {
    const citation = selectedCitation();
    get("edit").hidden = !citation?.items.length;
    get("fix").disabled = !citation;
    edit.entry.replaceChildren(...(citation?.items ?? []).map((item, index) =>
      option(page, item.title || `Reference ${index + 1}`, index)));
    showEntry();
  }
  async function list() {
    listed = await withWord(citations);
    options(page, citationSelect, listed.map(({ text }) => text || "Empty citation field"),
      listed.length ? "Choose a citation" : "No citations yet");
    showCitation();
  }
  function report({ written, kept, changed }) {
    const extra = changed.length ? " Some fields changed in Word. Read the citations again." : "";
    status.textContent = `${written} fields written.${kept.length ? ` ${kept.length} kept as edited.` : ""}${extra}`;
  }
  async function write(command, values = {}) {
    report(await withWord((doc) => run(command, { style: newStyle(), defaultStyle: true, ...values }, doc, fields)));
    await list();
  }

  const addQuery = get("add-search").elements.query;
  function clearAdd() {
    addResults = [];
    options(page, add.reference, [], "Search to find a reference");
    get("insert").disabled = true;
  }
  addQuery.addEventListener("input", clearAdd);
  add.reference.addEventListener("change", () => { get("insert").disabled = add.reference.value === ""; });
  get("add-search").addEventListener("submit", task(async () => {
    addResults = await search(addQuery.value.trim());
    options(page, add.reference, addResults.map(({ label }) => label), addResults.length ? "Choose a reference" : "No references found");
  }));
  get("add").addEventListener("submit", task(async () => {
    const selected = add.reference.value !== "" && addResults[Number(add.reference.value)];
    if (selected) await write("insert", { item: selected.id, page: add.page.value });
  }));

  get("read").addEventListener("click", task(list));
  citationSelect.addEventListener("change", showCitation);
  edit.entry.addEventListener("change", showEntry);
  edit.query.addEventListener("input", () => {
    options(page, edit.replacement, [], "Keep reference");
    replacements = [];
  });
  get("edit").addEventListener("submit", task(async (event) => {
    if (event.submitter.value === "search") {
      const query = edit.query.value.trim();
      if (!query) return;
      replacements = await search(query);
      options(page, edit.replacement, replacements.map(({ label }) => label),
        replacements.length ? "Keep reference" : "No replacements found");
      return;
    }
    const original = selectedCitation();
    const index = Number(edit.entry.value);
    const entry = original?.items[index];
    if (!entry) return;
    const choice = edit.replacement.value;
    const keepLocator = entry.label !== "page" && !edit.page.value.trim() && entry.locator
      ? { term: entry.label.trim().replaceAll(" ", "-"), value: String(entry.locator) } : undefined;
    await write("revise", {
      field: original.id, original, index, page: edit.page.value, keepLocator,
      item: choice === "" ? null : replacements[Number(choice)].id,
    });
  }));
  get("fix").addEventListener("click", task(async () => {
    const original = selectedCitation();
    if (original) await write("fix", { field: original.id, original });
  }));
  for (const command of ["bibliography", "refresh"]) {
    get(command).addEventListener("click", task(() => write(command)));
  }

  function updateClueButton() {
    get("cite-all").disabled = !choices.some(({ include, picks }) =>
      include.checked && picks.every((pick) => pick.value !== ""));
  }
  function renderClues() {
    clueList.replaceChildren();
    choices = [];
    found.matches.forEach((match, index) => {
      const item = page.createElement("li");
      const text = page.createElement("p");
      text.className = "clue-text";
      text.textContent = found.scan.clues[index].text;
      item.append(text);
      clueList.append(item);
      if (match.outcome === "invalid") {
        const why = page.createElement("p");
        why.textContent = {
          "empty-reference": "Every part of a clue needs a reference.",
          "too-long": "This clue is too long.",
          "too-many-references": "There are too many references in this clue.",
        }[match.error];
        item.append(why);
        return;
      }
      const include = page.createElement("input");
      include.type = "checkbox";
      const picks = match.references.map((reference) => {
        const label = page.createElement("label");
        const locator = reference.locator ? ` · ${reference.locator.term} ${reference.locator.value}` : "";
        label.textContent = reference.query + locator;
        const select = page.createElement("select");
        const labels = reference.candidates.map(({ title, authors, year }) => recordLabel(title, authors, year));
        options(page, select, labels, labels.length ? "Choose a reference" : "No match");
        if (reference.candidates.length) select.value = "0";
        select.disabled = !labels.length;
        label.append(select);
        item.append(label);
        return select;
      });
      include.checked = match.references.every(({ decided }) => decided);
      include.disabled = picks.some((pick) => pick.disabled);
      const label = page.createElement("label");
      label.className = "confirm";
      label.append(include, " Include in Cite All");
      item.append(label);
      include.addEventListener("change", updateClueButton);
      choices.push({ index, include, picks, references: match.references });
    });
    updateClueButton();
  }
  get("find").addEventListener("click", task(async () => {
    choices = [];
    updateClueButton();
    clueList.replaceChildren();
    found = await withWord((doc) => findClues(doc, (params) => rpc("clues", params)));
    renderClues();
    status.textContent = found.matches.length ? `${found.matches.length} clues found.` : "No clues found.";
  }));
  get("cite-all").addEventListener("click", task(async () => {
    const selected = choices.filter(({ include }) => include.checked && !include.disabled)
      .map(({ index, picks, references }) => ({
        index,
        references: references.map(({ candidates, locator, prefix }, at) => ({
          item: { by: "id", value: candidates[Number(picks[at].value)].item },
          locator,
          ...(prefix ? { prefix } : {}),
        })),
      }));
    if (!selected.length) return;
    await withWord((doc) => citeClues(doc, found.scan, selected, fields, newStyle()));
    choices = [];
    found = null;
    clueList.replaceChildren();
    updateClueButton();
    status.textContent = `${selected.length} clues cited.`;
    await list();
  }));
  clearAdd();
  void task(list)();
}

if (globalThis.Office) {
  Office.onReady(({ host, platform }) => mountPane(document, Office, Word, host, platform));
}
