// SPDX-License-Identifier: MIT
import { citations, citeClues, documentStyle, findClues, run } from "./client.mjs";
import { document as wordDocument } from "./office.mjs";
import { webDarkTheme, webLightTheme } from "./vendor/fluent-themes.mjs";

const words = {
  views: "Word task pane",
  cite: "Cite",
  document: "In This Document",
  clues: "Clues",
  waiting: "Waiting for desktop Word.",
  desktop: "Ibis needs desktop Word on Mac or Windows. Update Word if you’re already using the desktop app.",
  searchLibrary: "Search your library",
  searchReplacement: "Search for a replacement",
  clearSearch: "Clear Search",
  dismiss: "Dismiss Message",
  references: "References",
  noResults: "No references found.",
  untitled: "Untitled reference",
  page: "Page",
  pageFor: (title) => `Page for ${title}`,
  style: "Citation Style",
  styleForNew: "Citation style",
  restyled: (title) => `The document now uses ${title}.`,
  insert: "Insert Citation",
  citations: "Citations",
  read: "Refresh",
  noCitations: "No citations yet.",
  emptyCitation: "Empty citation",
  manual: "Edited by hand",
  missing: "Reference details missing",
  locked: "Locked in Zotero",
  fix: "Fix",
  swap: "Swap",
  cancel: "Cancel",
  save: "Save",
  bibliography: "Insert Bibliography",
  refresh: "Refresh All Citations",
  clueHelp: "Type a clue like ",
  clueExample: "[cite: Rivera, marsh maps, p. 42]",
  cluePeriod: ".",
  clueLocator: ({ term, value }) => term === "page" ? `p. ${value}` : `${term.replaceAll("-", " ")} ${value}`,
  find: "Find Clues",
  pick: "Pick Another Match",
  hideMatches: "Hide Matches",
  include: (clue) => `Include ${clue} in Cite All`,
  noMatch: "No match found",
  citeAll: "Cite All",
  ready: (count, total) => `${count} of ${total} clues ready`,
  cluesFound: (count) => count ? `${count} ${count === 1 ? "clue" : "clues"} found.` : "No clues found.",
  cluesCited: (count) => `${count} ${count === 1 ? "clue" : "clues"} cited.`,
  invalidClue: {
    "empty-reference": "Every part of a clue needs a reference.",
    "too-long": "This clue is too long.",
    "too-many-references": "There are too many references in this clue.",
  },
  writeResult: (count) => count ? `${count} ${count === 1 ? "update" : "updates"} made in Word.` : "No updates needed.",
  kept: (count) => `${count} kept as edited.`,
  changed: "Some citations changed in Word. Refresh the list and try again.",
  unavailable: "Ibis could not answer. Open Ibis, then try again.",
  noLibrary: "Choose a library in Ibis, then try again.",
  wordError: "Word could not finish this action.",
  didNotFinish: "Ibis could not update the citations.",
  emptyLeft: " An empty citation or bibliography may still be in the document.",
  refusals: {
    "no-style": "Choose a citation style for this document.",
    "unknown-style": "Ibis does not recognise this citation style.",
    "unreadable-prefs": "Ibis could not read the citation preferences in this document.",
    "unreadable-field": "Ibis could not read a citation. Check for a missing reference and try Swap.",
    "same-id": "Ibis could not tell two citations apart. Refresh the list and try again.",
    reference: "Ibis could not find a reference in your library.",
    citation: "This citation style cannot format one of the references as requested.",
    "locator-not-printed": "This citation style cannot show the page or section you entered.",
    "style-cannot-write": "This citation style cannot format the document’s citations.",
  },
};

const savedView = "ibis-word-view";
const searchDelay = 150;

async function rpc(method, params) {
  let failure = words.unavailable;
  try {
    const response = await fetch("/rpc", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ method, params }),
    });
    const answer = await response.json();
    if (response.ok && answer.ok) return answer.data;
    if (answer.error === "library") failure = words.noLibrary;
  } catch {
    // A stopped server can fail before it sends a response.
  }
  throw new Error(failure);
}

async function search(query) {
  const { hits } = await rpc("search", { query, limit: 20 });
  return hits.filter(({ item }) => item.object.kind === "record").map(({ item }) => {
    const { csl, id } = item.object.data;
    const authors = (csl.author ?? []).map(({ literal, given, family }) =>
      literal || [given, family].filter(Boolean).join(" ")).filter(Boolean);
    return { id, title: csl.title, authors, year: csl.issued?.["date-parts"]?.[0]?.[0] };
  });
}

function readView(page) {
  try {
    return page.defaultView.localStorage.getItem(savedView);
  } catch {
    return null;
  }
}

function rememberView(page, id) {
  try {
    page.defaultView.localStorage.setItem(savedView, id);
  } catch {
    // Word's webview can restrict storage.
  }
}

function luminance(color) {
  const hex = /^#?([0-9a-f]{6}|[0-9a-f]{3})$/i.exec(color?.trim());
  if (!hex) return undefined;
  const channels = hex[1].length === 3 ? hex[1].replace(/./g, "$&$&") : hex[1];
  const [red, green, blue] = channels.match(/../g).map((pair) => {
    const srgb = parseInt(pair, 16) / 255;
    return srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

export function mountPane(page, office, word, host, platform) {
  const get = (id) => page.getElementById(id);
  const controls = get("controls");
  const status = get("status");
  const welcome = get("welcome");
  const systemDark = page.defaultView.matchMedia("(prefers-color-scheme: dark)");
  let appliedTheme;
  function applyTheme(theme) {
    const background = luminance(theme?.bodyBackgroundColor);
    const foreground = luminance(theme?.bodyForegroundColor);
    const dark = background == null ? systemDark.matches
      : foreground == null || background === foreground ? background < 0.179 : background < foreground;
    const next = dark ? "dark" : "light";
    if (next === appliedTheme) return;
    appliedTheme = page.documentElement.dataset.theme = next;
    globalThis.Fluent.setTheme(dark ? webDarkTheme : webLightTheme);
  }
  const officeTheme = office.context?.officeTheme;
  applyTheme(officeTheme);
  systemDark.addEventListener("change", () => applyTheme(office.context?.officeTheme));
  // Word for Windows updates officeTheme without raising OfficeThemeChanged,
  // so look again when the pane gains focus and every few seconds.
  if (officeTheme) {
    const again = () => applyTheme(office.context.officeTheme);
    page.defaultView?.addEventListener("focus", again);
    page.addEventListener?.("visibilitychange", again);
    page.defaultView?.setInterval(again, 2000);
  }
  const themeChanged = office.EventType?.OfficeThemeChanged;
  if (officeTheme && themeChanged) {
    try {
      office.context.document?.addHandlerAsync?.(themeChanged, (event) => applyTheme(event.officeTheme));
    } catch {
      // Some hosts expose the theme without supporting its change event.
    }
  }
  if (host !== office.HostType.Word || ![office.PlatformType.PC, office.PlatformType.Mac].includes(platform)
    || !office.context.requirements.isSetSupported("WordApi", "1.5")) {
    welcome.dataset.refused = "";
    welcome.textContent = words.desktop;
    return;
  }

  const withWord = (callback) => word.run((context) => callback(wordDocument(context)));
  const fields = (params) => rpc("fields", params);
  const style = get("style");
  const newStyle = () => {
    const typed = style.control.value.trim();
    return (typed === style.displayValue ? style.value : typed) || "apa";
  };
  // Fluent matches the displayed title on blur. Commit a typed CSL ID too,
  // including IDs that are prefixes of a suggested title.
  style.addEventListener("change", (event) => {
    if (event.target !== style.control) return;
    const typed = style.control.value.trim();
    const match = style.options.find(({ freeform, value, text }) => !freeform && (value === typed || text === typed));
    if (match) {
      style.control.value = match.text;
    } else {
      const custom = style.querySelector("fluent-option[freeform]");
      custom.value = typed;
      style.control.value = custom.text;
    }
  }, { capture: true });
  style.addEventListener("keydown", (event) => {
    if (event.key === "Enter") event.preventDefault();
  });
  const tablist = get("tabs");
  const views = get("views");
  let activeTab;
  let busy = false;
  const dismiss = get("dismiss");
  dismiss.addEventListener("click", () => {
    tell("");
    activeTab.focus();
  });

  function element(tag, className, text) {
    const node = page.createElement(tag);
    if (className) node.className = className;
    if (text != null) node.textContent = text;
    return node;
  }

  function button(appearance, text, action) {
    const node = element("fluent-button", null, text);
    if (appearance) node.setAttribute("appearance", appearance);
    node.addEventListener("click", action);
    return node;
  }

  function icon(name, slot) {
    const namespace = "http://www.w3.org/2000/svg";
    const svg = page.createElementNS(namespace, "svg");
    const use = page.createElementNS(namespace, "use");
    svg.setAttribute("class", "icon");
    svg.setAttribute("aria-hidden", "true");
    if (slot) svg.setAttribute("slot", slot);
    use.setAttribute("href", `#icon-${name}`);
    svg.append(use);
    return svg;
  }

  rpc("styles", { limit: 100 }).then(({ styles }) => {
    const list = get("style-options");
    for (const { id, title, curated } of styles) {
      if (!curated || id === "apa") continue;
      const option = element("fluent-option", null, title);
      option.setAttribute("value", id);
      list.append(option);
    }
  }).catch(() => {
    // The field still accepts a style ID when the catalogue is unavailable.
  }).finally(() => readStyle().catch(() => {
    // Word may not be ready yet; the next list of citations reads it.
  }));

  function tell(message, tone = "info") {
    if (message) {
      status.setAttribute("intent", tone);
      status.querySelector("use").setAttribute("href", `#icon-${tone}`);
    }
    status.hidden = !message;
    get("status-text").textContent = message;
  }

  function showError(error) {
    let message = error?.message || words.wordError;
    const refusal = /^Ibis refused: ([a-z-]+)(\.|$)/.exec(message);
    if (refusal) message = (words.refusals[refusal[1]] ?? words.didNotFinish)
      + (message.includes("Its empty field") ? words.emptyLeft : "");
    tell(message, "error");
  }

  async function perform(trigger, action, fallback) {
    if (busy) return;
    const focused = page.activeElement;
    busy = true;
    tablist.inert = views.inert = true;
    trigger.dataset.busy = "";
    trigger.setAttribute("aria-busy", "true");
    const spinner = element("fluent-spinner");
    spinner.setAttribute("size", "tiny");
    spinner.setAttribute("slot", "start");
    spinner.setAttribute("aria-hidden", "true");
    if (trigger.getAttribute("appearance") === "primary") spinner.setAttribute("appearance", "inverted");
    trigger.prepend(spinner);
    tell("");
    try {
      await action();
    } catch (error) {
      showError(error);
    } finally {
      busy = false;
      tablist.inert = views.inert = false;
      spinner.remove();
      delete trigger.dataset.busy;
      trigger.removeAttribute("aria-busy");
      if (page.activeElement === page.body) {
        const target = focused?.isConnected && !focused.disabled && !focused.closest("[hidden]")
          && focused !== page.body ? focused : fallback?.();
        target?.focus({ preventScroll: true });
      }
    }
  }

  function recordRow(node, { title, authors = [], year }) {
    const byline = element("span", "byline");
    byline.append(element("span", "row-meta", authors.join(", ")));
    if (year != null) byline.append(element("span", "row-year", year));
    node.replaceChildren(element("span", "row-title", title || words.untitled), byline);
  }

  function searchBox(label) {
    const box = get("search-box").content.firstElementChild.cloneNode(true);
    box.setAttribute("placeholder", label);
    const clear = box.querySelector("fluent-button");
    clear.setAttribute("aria-label", words.clearSearch);
    clear.title = words.clearSearch;
    return box;
  }

  // The main search and in-place swaps share the same keyboard and selection rules.
  function picker(box, list, empty, { choose, highlight, chooseOnClick = false }) {
    const input = box.control;
    input.setAttribute("role", "combobox");
    input.setAttribute("aria-label", box.getAttribute("placeholder"));
    input.setAttribute("aria-autocomplete", "list");
    input.setAttribute("aria-expanded", "false");
    input.ariaControlsElements = [list];
    const clear = box.querySelector("fluent-button");
    let timer;
    let version = 0;
    let results = [];
    let rows = [];
    let selected = -1;
    function select(index, scroll = false) {
      rows[selected]?.setAttribute("aria-selected", "false");
      selected = index;
      const row = rows[index];
      if (row) {
        input.ariaActiveDescendantElement = row;
        row.setAttribute("aria-selected", "true");
        if (scroll) row.scrollIntoView({ block: "nearest" });
      } else {
        input.ariaActiveDescendantElement = null;
      }
      highlight?.(Boolean(row));
    }
    function reset() {
      clearTimeout(timer);
      version += 1;
      select(-1);
      list.replaceChildren();
      list.hidden = true;
      input.setAttribute("aria-expanded", "false");
      empty.hidden = true;
      results = [];
      rows = [];
    }
    function clearQuery() {
      box.value = "";
      clear.hidden = true;
      reset();
      input.focus({ preventScroll: true });
    }
    clear.addEventListener("click", clearQuery);
    input.addEventListener("input", () => {
      clear.hidden = !input.value;
      reset();
      if (status.getAttribute("intent") === "error") tell("");
      const query = input.value.trim();
      if (!query) return;
      const request = version;
      const current = () => version === request && input.isConnected;
      timer = setTimeout(async () => {
        try {
          const matches = await search(query);
          if (!current()) return;
          results = matches;
          rows = matches.map((match, index) => {
            const row = element("div", "choice");
            row.id = `${list.id}-${index}`;
            row.setAttribute("role", "option");
            row.setAttribute("aria-selected", "false");
            recordRow(row, match);
            row.addEventListener("mousedown", (event) => event.preventDefault());
            row.addEventListener("click", () => {
              if (busy) return;
              select(index);
              input.focus({ preventScroll: true });
              if (chooseOnClick) choose(match);
            });
            return row;
          });
          list.replaceChildren(...rows);
          if (rows.length) {
            list.hidden = false;
            input.setAttribute("aria-expanded", "true");
            select(0);
          } else {
            empty.textContent = words.noResults;
            empty.hidden = false;
          }
        } catch (error) {
          if (current()) showError(error);
        }
      }, searchDelay);
    });
    input.addEventListener("keydown", (event) => {
      if (busy || event.isComposing || event.keyCode === 229) return;
      if (event.key === "Enter") {
        event.preventDefault();
        event.stopPropagation();
        if (rows[selected]) choose(results[selected]);
      } else if (rows.length && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
        event.preventDefault();
        const step = event.key === "ArrowDown" ? 1 : -1;
        select(Math.max(0, Math.min(rows.length - 1, selected + step)), true);
      } else if (event.key === "Escape" && input.value) {
        event.preventDefault();
        clearQuery();
      }
    });
    return { selected: () => rows[selected] && results[selected], reset };
  }

  function report({ written, kept, changed }) {
    const parts = [words.writeResult(written)];
    if (kept.length) parts.push(words.kept(kept.length));
    if (changed.length) parts.push(words.changed);
    tell(parts.join(" "), kept.length || changed.length ? "warning" : written ? "success" : "info");
  }

  async function write(command, values = {}) {
    const result = await withWord((doc) => run(command, { style: newStyle(), defaultStyle: true, ...values }, doc, fields));
    await listCitations();
    report(result);
  }

  // The style menu shows the document's own style, and choosing another one
  // restyles the document. A document with no citations yet takes the
  // chosen style with its first one.
  let shownStyle = null;
  function showStyle(id) {
    shownStyle = id;
    if (!id) return;
    const match = style.options.find(({ freeform, value }) => !freeform && value === id);
    const option = match ?? style.querySelector("fluent-option[freeform]");
    if (!match) {
      option.value = id;
      option.textContent = id;
    }
    // One check: the dropdown keeps an earlier option selected otherwise.
    for (const other of style.options) other.selected = other === option;
    style.control.value = option.text;
  }
  async function readStyle() {
    showStyle(await withWord(documentStyle));
  }
  style.addEventListener("change", () => {
    const chosen = newStyle();
    if (!shownStyle || chosen === shownStyle) return;
    void perform(style, async () => {
      const result = await withWord((doc) => run("refresh", { style: chosen, defaultStyle: false }, doc, fields));
      await listCitations();
      shownStyle = chosen;
      report(result);
      if (!result.changed.length) tell(words.restyled(style.control.value), "success");
    });
  });

  const insert = get("insert");
  const add = get("insert-form");
  const results = get("results");
  const query = searchBox(words.searchLibrary);
  query.id = "query";
  get("library-search").append(query);
  const library = picker(query, results, get("search-empty"), {
    choose: () => add.requestSubmit(),
    highlight: (selected) => { insert.disabled = !selected; },
  });
  add.addEventListener("submit", (event) => {
    event.preventDefault();
    const selected = library.selected();
    if (selected) void perform(insert, () => write("insert", { item: selected.id, page: get("page").value }));
  });

  const citationList = get("citations");
  let closeEditor;
  let swapId = 0;

  function editCitation(citation, row, toggle) {
    const form = element("form", "editor");
    form.id = toggle.getAttribute("aria-controls");
    const changes = [];
    let closeSwap;
    for (const [index, original] of citation.items.entries()) {
      const initialPage = original.label === "page" ? String(original.locator) : "";
      const reference = element("div", "reference");
      const title = element("span", "row-title", original.title || (original.missing ? words.missing : words.untitled));
      const locator = element("fluent-text-input", "page", words.page);
      locator.setAttribute("control-size", "small");
      locator.value = initialPage;
      if (original.locator && original.label !== "page") locator.placeholder = `${original.label} ${original.locator}`;
      let replacement;
      changes.push(() => {
        if (!replacement && locator.value.trim() === initialPage.trim()) return null;
        const keepLocator = original.label !== "page" && !locator.value.trim() && original.locator
          ? { term: original.label.trim().replaceAll(" ", "-"), value: String(original.locator) }
          : undefined;
        return { index, item: replacement?.id, page: locator.value, keepLocator, missing: original.missing };
      });

      const id = `swap-${++swapId}`;
      let panel;
      let panelPicker;
      const swap = button("subtle", words.swap, () => {
        if (closeSwap === close) {
          close();
          return;
        }
        closeSwap?.();
        panel = element("div", "swap-picker");
        panel.id = id;
        const results = element("div", "rows");
        results.setAttribute("role", "listbox");
        results.setAttribute("aria-label", words.references);
        results.id = `${id}-results`;
        results.hidden = true;
        const query = searchBox(words.searchReplacement);
        const empty = element("p", "empty");
        empty.hidden = true;
        panel.append(query, results, empty);
        reference.append(panel);
        panelPicker = picker(query, results, empty, {
          chooseOnClick: true,
          choose: (match) => {
            replacement = match;
            title.textContent = match.title || words.untitled;
            locator.control.setAttribute("aria-label", words.pageFor(title.textContent));
            close();
            swap.focus({ preventScroll: true });
          },
        });
        swap.setAttribute("aria-expanded", "true");
        closeSwap = close;
        query.focus();
      });
      function close() {
        panelPicker.reset();
        panel.remove();
        swap.setAttribute("aria-expanded", "false");
        closeSwap = undefined;
      }
      swap.setAttribute("aria-expanded", "false");
      swap.setAttribute("aria-controls", id);
      swap.setAttribute("size", "small");
      swap.prepend(icon("link", "start"));
      reference.append(title, locator, swap);
      form.append(reference);
    }
    const actions = element("div", "editor-actions");
    const cancel = button(null, words.cancel, () => {
      closeEditor?.();
      toggle.focus({ preventScroll: true });
    });
    const save = element("fluent-button", null, words.save);
    save.setAttribute("appearance", "primary");
    save.type = "submit";
    actions.append(cancel, save);
    form.append(actions);
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const revisions = changes.map((read) => read()).filter(Boolean).sort((a, b) => Number(b.missing) - Number(a.missing));
      if (!revisions.length) {
        closeEditor?.();
        toggle.focus({ preventScroll: true });
        return;
      }
      void perform(save, () => write("revise", { field: citation.id, original: citation, revisions }),
        () => get(toggle.id) ?? get("read"));
    });
    row.append(form);
    for (const reference of form.querySelectorAll(".reference")) {
      const title = reference.querySelector(".row-title");
      reference.querySelector(".page").control.setAttribute("aria-label", words.pageFor(title.textContent));
    }
    row.dataset.open = "";
    toggle.setAttribute("aria-expanded", "true");
    toggle.querySelector("use").setAttribute("href", "#icon-chevron-down");
    closeEditor = () => {
      closeSwap?.();
      form.remove();
      delete row.dataset.open;
      toggle.setAttribute("aria-expanded", "false");
      toggle.querySelector("use").setAttribute("href", "#icon-chevron-right");
      closeEditor = undefined;
    };
  }

  function statusNote(text) {
    const note = element("span", "status-note");
    note.append(icon("warning"), text);
    return note;
  }

  async function listCitations() {
    const listed = await withWord(citations);
    await readStyle();
    closeEditor?.();
    const rows = listed.map((citation, index) => {
      const row = element("li", "citation");
      const name = citation.text || words.emptyCitation;
      const titles = citation.items.map((item) => item.title || (item.missing ? words.missing : words.untitled));
      const toggle = button("subtle", null, () => {
        const wasOpen = toggle.getAttribute("aria-expanded") === "true";
        closeEditor?.();
        if (!wasOpen && citation.items.length) editCitation(citation, row, toggle);
      });
      toggle.className = "list-button";
      toggle.id = `citation-${index}`;
      if (citation.items.length) {
        toggle.setAttribute("aria-expanded", "false");
        toggle.setAttribute("aria-controls", `edit-${index}`);
        toggle.append(icon("chevron-right", "end"));
      } else {
        toggle.disabled = true;
      }
      const copy = element("span", "row-copy");
      copy.append(element("span", "row-title", name));
      if (titles.length) copy.append(element("span", "row-meta", titles.join(" · ")));
      toggle.append(copy);
      row.append(toggle);
      const issues = [citation.edited && words.manual, citation.missing && words.missing, citation.locked && words.locked].filter(Boolean);
      if (issues.length) {
        const caution = element("div", "caution");
        const note = statusNote(issues.join(" · "));
        const fix = button("subtle", words.fix, () => void perform(fix,
          () => write("fix", { field: citation.id, original: citation }), () => get(toggle.id) ?? get("read")));
        fix.setAttribute("size", "small");
        caution.append(note, fix);
        row.append(caution);
      }
      return row;
    });
    citationList.replaceChildren(...rows);
    get("document-empty").hidden = Boolean(rows.length);
  }

  const read = get("read");
  read.addEventListener("click", () => void perform(read, listCitations));
  for (const command of ["bibliography", "refresh"]) {
    const trigger = get(command);
    trigger.addEventListener("click", () => void perform(trigger, () => write(command)));
  }

  const clueList = get("clue-results");
  const citeAll = get("cite-all");
  let found;
  let choices = [];

  function selectedClues() {
    return choices.filter(({ include }) => include.checked && !include.disabled);
  }

  function countClues() {
    const count = selectedClues().length;
    const total = found?.matches.length ?? 0;
    get("clue-count").textContent = total ? words.ready(count, total) : "";
    citeAll.disabled = !count;
  }

  function renderClues() {
    choices = [];
    const rows = (found?.matches ?? []).map((match, index) => {
      const clue = found.scan.clues[index].text;
      const row = element("li", "clue");
      const meta = element("span", "row-meta", clue);
      meta.title = clue;
      row.append(meta);
      if (match.outcome === "invalid") {
        row.append(statusNote(words.invalidClue[match.error]));
        return row;
      }

      const picks = match.references.map(() => 0);
      const include = element("fluent-checkbox");
      include.setAttribute("aria-label", words.include(clue));
      include.disabled = !match.references.every(({ candidates }) => candidates.length);
      include.checked = !include.disabled && match.references.every(({ decided }) => decided);
      include.addEventListener("change", countClues);
      choices.push({ index, include, picks, references: match.references });

      const summary = element("label");
      summary.htmlFor = include.id = `include-${index}`;
      function showPicks() {
        summary.replaceChildren(...match.references.map(({ locator, candidates }, at) => {
          const reference = element("span", "clue-reference");
          const title = element("span", "row-title clue-title", candidates[picks[at]]
            ? candidates[picks[at]].title || words.untitled
            : words.noMatch);
          reference.append(title);
          if (locator) reference.append(element("span", "clue-locator", words.clueLocator(locator)));
          return reference;
        }));
      }
      showPicks();
      const head = element("div", "match");
      head.append(include, summary);
      row.append(head);

      const alternatives = element("div", "alternatives");
      alternatives.id = `alternatives-${index}`;
      alternatives.hidden = true;
      const disclosure = button("subtle", null, () => {
        alternatives.hidden = !alternatives.hidden;
        disclosure.setAttribute("aria-expanded", String(!alternatives.hidden));
        disclosure.setAttribute("aria-label", alternatives.hidden ? words.pick : words.hideMatches);
        disclosure.querySelector("use").setAttribute("href", alternatives.hidden ? "#icon-chevron-down" : "#icon-chevron-up");
      });
      disclosure.setAttribute("icon-only", "");
      disclosure.setAttribute("size", "small");
      disclosure.append(icon("chevron-down"));
      disclosure.setAttribute("aria-label", words.pick);
      disclosure.title = words.pick;
      disclosure.setAttribute("aria-expanded", "false");
      disclosure.setAttribute("aria-controls", alternatives.id);
      if (match.references.some(({ candidates }) => candidates.length > 1)) {
        head.append(disclosure);
        row.append(alternatives);
      }
      match.references.forEach(({ query, candidates }, at) => {
        if (candidates.length < 2) return;
        if (match.references.length > 1) alternatives.append(element("p", "row-meta", query));
        const list = element("div", "alternative-list");
        const buttons = candidates.slice(0, 5).map((candidate, choice) => {
          const pick = button("subtle", null, () => {
            buttons[picks[at]].setAttribute("aria-pressed", "false");
            picks[at] = choice;
            pick.setAttribute("aria-pressed", "true");
            showPicks();
          });
          pick.setAttribute("aria-pressed", String(choice === 0));
          pick.className = "list-button";
          const copy = element("span", "row-copy");
          recordRow(copy, candidate);
          pick.append(copy);
          return pick;
        });
        list.append(...buttons);
        alternatives.append(list);
      });
      return row;
    });
    clueList.replaceChildren(...rows);
    countClues();
  }

  const find = get("find");
  find.addEventListener("click", () => void perform(find, async () => {
    found = undefined;
    renderClues();
    found = await withWord((doc) => findClues(doc, (params) => rpc("clues", params)));
    renderClues();
    tell(words.cluesFound(found.matches.length));
  }));
  citeAll.addEventListener("click", () => void perform(citeAll, async () => {
    const selected = selectedClues().map(({ index, picks, references }) => ({
      index,
      references: references.map(({ candidates, locator, prefix }, at) => ({
        item: { by: "id", value: candidates[picks[at]].item },
        locator,
        ...(prefix ? { prefix } : {}),
      })),
    }));
    if (!selected.length) return;
    const result = await withWord((doc) => citeClues(doc, found.scan, selected, fields, newStyle()));
    found = undefined;
    renderClues();
    await listCitations();
    const message = words.cluesCited(selected.length);
    tell(result.changed.length ? `${message} ${words.changed}` : message, result.changed.length ? "warning" : "success");
  }, () => find));

  function open(tab) {
    if (busy || !tab || tab === activeTab) return;
    activeTab = tab;
    rememberView(page, tab.id);
    if (tab.id === "tab-document") void perform(read, listCitations, () => tab);
  }

  tablist.addEventListener("change", (event) => open(event.detail));
  welcome.hidden = true;
  controls.hidden = false;
  const saved = get(readView(page));
  if (saved?.parentElement === tablist) tablist.activeid = saved.id;
  if (tablist.activetab) open(tablist.activetab);
}

function start(page) {
  for (const node of page.querySelectorAll("[data-word], [data-label], [data-tip]")) {
    if (node.dataset.word) node.textContent = words[node.dataset.word];
    if (node.dataset.label) node.setAttribute("aria-label", words[node.dataset.label]);
    if (node.dataset.tip) node.title = words[node.dataset.tip];
  }
  const example = page.createElement("code");
  example.className = "clue-token";
  example.textContent = words.clueExample;
  page.getElementById("clue-help").append(words.clueHelp, example, words.cluePeriod);
  page.getElementById("welcome").textContent = words.waiting;
}

if (globalThis.document) {
  start(document);
  await import("./vendor/web-components.min.js");
  globalThis.Office?.onReady(({ host, platform }) => mountPane(document, Office, globalThis.Word, host, platform));
}
