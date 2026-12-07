// SPDX-License-Identifier: MIT
import { citations, citedRecords, citeClues, documentLanguage, documentStyle, findClues, run, unlink } from "./client.mjs";
import { spaceAfter, textDocument, document as wordDocument } from "./office.mjs";
import { webDarkTheme, webLightTheme } from "./vendor/fluent-themes.mjs";

const words = {
  views: "Ibis task pane",
  cite: "Cite",
  document: "Document",
  clues: "Placeholders",
  waiting: "Waiting for Office.",
  desktop: "Ibis needs desktop Word, PowerPoint or Excel on Mac or Windows. Update Office if you’re already using the desktop app.",
  shortcut: (keys) => `${keys} brings Ibis back with the search ready.`,
  plainText: "Citations here are plain text. Ibis keeps what this file cites for its reference list.",
  referenceList: "Insert Reference List",
  nowhere: "Click where the citation goes, in a slide’s text or a cell, then try again.",
  unsaved: "The citation is in, but Ibis could not note it for the reference list.",
  searchLibrary: "Search your library",
  searchReplacement: "Search for a replacement",
  clearSearch: "Clear Search",
  dismiss: "Dismiss Message",
  references: "References",
  noResults: "No references found.",
  lookUp: (identifier) => `Look Up ${identifier}`,
  online: "Not in your library. Ibis can look it up online.",
  onlineOff: "Turn on Online actions in Ibis Settings to cite by DOI, ISBN, PubMed or arXiv ID.",
  onlineNotFound: "Nothing was found for that identifier.",
  onlineService: "The lookup service did not answer. Try again in a moment.",
  startTitle: "Cite as you write",
  startSearch: "Search your library by author, title or year. Add a page or chapter after it, like Vale 2024 p. 41.",
  startInsert: " inserts the citation.",
  startAdd: " adds another reference to it.",
  citedHere: "Cited in This Document",
  citedInFile: "Cited in This File",
  citedTimes: (count) => `cited ${count} times`,
  exportCited: "Copy Cited Works",
  findInPdf: "Find in PDF",
  pdfWords: "Words to find",
  backToResults: "Back to results",
  pdfNothing: "Those words are not in this PDF.",
  pdfPage: (page) => `PDF page ${page}`,
  printedPage: (page) => `p. ${page}`,
  quote: "Quote",
  showPage: "Show Page",
  hidePage: "Hide Page",
  zoomPage: "Click to zoom in or out",
  readingList: "Reading List",
  untitledHeading: "Untitled heading",
  copied: (format, count) => `Copied ${count === 1 ? "1 work" : `${count} works`} as ${format}.`,
  notCopied: "Word did not allow copying. Try again.",
  nothingCited: "This document cites nothing yet.",
  citeAgain: (title) => `Search for ${title}`,
  locator: "Locator",
  locatorFor: (title) => `Locator for ${title}`,
  // CSL's locator terms, in the order people reach for them.
  terms: {
    page: "Page", chapter: "Chapter", section: "Section", paragraph: "Paragraph", figure: "Figure",
    table: "Table", line: "Line", note: "Note", volume: "Volume", issue: "Issue", part: "Part",
    book: "Book", column: "Column", folio: "Folio", verse: "Verse", act: "Act", scene: "Scene",
    appendix: "Appendix", equation: "Equation", supplement: "Supplement", rule: "Rule",
    canon: "Canon", opus: "Opus", "article-locator": "Article", "title-locator": "Title",
    "sub-verbo": "Sub Verbo", version: "Version", timestamp: "Time", elocation: "Location",
  },
  untitled: "Untitled reference",
  style: "Citation Style",
  styleForNew: "Citation style",
  restyled: (title) => `The document now uses ${title}.`,
  insert: "Insert Citation",
  add: "Add",
  addTip: (key) => `Add another reference to this citation (${key}+Enter)`,
  more: "More",
  prefix: "Text Before",
  suffix: "Text After",
  omitAuthor: "Omit author",
  authorOmitted: "author omitted",
  inCitation: "In This Citation",
  remove: (title) => `Remove ${title}`,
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
  language: "Citation language",
  styleLanguage: "Style’s language",
  unlink: "Unlink Citations",
  unlinkTitle: "Unlink citations?",
  unlinkBody: "Every citation and the bibliography become plain text. Ibis and Zotero can no longer update them. Word’s Undo brings them back.",
  unlinkConfirm: "Unlink",
  unlinked: "The citations and bibliography are now plain text.",
  clueHelp: "While you write, type a placeholder like ",
  clueExample: "[cite: Rivera, marsh maps, p. 42]",
  cluePeriod: ". Find Placeholders shows what each one matches, and Cite All turns them into citations.",
  clueLocator: ({ term, value }) => term === "page" ? `p. ${value}` : `${term.replaceAll("-", " ")} ${value}`,
  find: "Find Placeholders",
  pick: "Pick Another Match",
  hideMatches: "Hide Matches",
  include: (clue) => `Include ${clue} in Cite All`,
  noMatch: "No match found",
  citeAll: "Cite All",
  ready: (count, total) => `${count} of ${total} ready`,
  noClues: "No placeholders found.",
  cluesCited: (count) => `${count} ${count === 1 ? "placeholder" : "placeholders"} cited.`,
  invalidClue: {
    "empty-reference": "Every part of a placeholder needs a reference.",
    "too-long": "This placeholder is too long.",
    "too-many-references": "There are too many references in this placeholder.",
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
    failure = {
      library: words.noLibrary,
      "online-off": words.onlineOff,
      "online-not-found": words.onlineNotFound,
      "online-service": words.onlineService,
    }[answer.error] ?? failure;
  } catch {
    // A stopped server can fail before it sends a response.
  }
  throw new Error(failure);
}

function match({ csl, id }) {
  const authors = (csl.author ?? []).map(({ literal, given, family }) =>
    literal || [given, family].filter(Boolean).join(" ")).filter(Boolean);
  return { id, title: csl.title, authors, year: csl.issued?.["date-parts"]?.[0]?.[0], csl };
}

// What a reference is beyond its title and authors, to tell one from another
// without opening the library: where it appeared, its DOI, abstract and tags.
function about(csl = {}) {
  const text = (value) => (typeof value === "string" || typeof value === "number" ? String(value).trim() : "");
  const issue = text(csl.issue) ? `(${text(csl.issue)})` : "";
  const volume = [text(csl.volume), issue].join("");
  const place = text(csl["container-title"]) || text(csl.publisher);
  const source = [[place, volume].filter(Boolean).join(" "), text(csl.page)].filter(Boolean).join(", ");
  const tags = text(csl.keyword).split(/[,;]/).map((tag) => tag.trim()).filter(Boolean);
  return { source, doi: text(csl.DOI), abstract: text(csl.abstract), tags };
}

// The engine's display names the reference as the picker does, with why it matched.
async function search(query, cited, interpret = false) {
  const { hits, shorthand, list } = await rpc("search", { query, limit: 20, cited, interpret_locator: interpret });
  const matches = hits.filter(({ item, display }) => display && item.object.kind === "record").map(({ item, display }) => ({
    ...match(item.object.data),
    title: display.title,
    year: undefined,
    summary: [display.byline, ...display.match_reasons].filter(Boolean).join(" · "),
  }));
  // A DOI, ISBN, PubMed or arXiv ID the library lacks can be looked up.
  const missing = list?.missing?.length === 1 ? list.missing[0] : null;
  return { matches, shorthand, missing };
}

/** A lookup's record, cited without saving it to a library. */
async function lookUp(identifier) {
  // The record is CSL-JSON; the id is the one the engine cites it by.
  const { id, record } = await rpc("lookup", { identifier });
  return { ...match({ csl: record, id }), record: JSON.stringify(record) };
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
  // The theme Office last reported. Word for Mac keeps the one it opened with
  // when the system changes appearance, so then the system's own is followed.
  let reported = JSON.stringify(officeTheme ?? null);
  const fromOffice = (theme) => {
    reported = JSON.stringify(theme ?? null);
    applyTheme(theme);
  };
  systemDark.addEventListener("change", () => {
    const theme = office.context?.officeTheme;
    if (JSON.stringify(theme ?? null) === reported) applyTheme(undefined);
    else fromOffice(theme);
  });
  // Word for Windows updates officeTheme without raising OfficeThemeChanged,
  // so look again when the pane gains focus and every few seconds.
  if (officeTheme) {
    const again = () => {
      const theme = office.context.officeTheme;
      if (JSON.stringify(theme ?? null) !== reported) fromOffice(theme);
    };
    page.defaultView?.addEventListener("focus", again);
    page.addEventListener?.("visibilitychange", again);
    page.defaultView?.setInterval(again, 2000);
  }
  const themeChanged = office.EventType?.OfficeThemeChanged;
  if (officeTheme && themeChanged) {
    try {
      office.context.document?.addHandlerAsync?.(themeChanged, (event) => fromOffice(event.officeTheme));
    } catch {
      // Some hosts expose the theme without supporting its change event.
    }
  }
  // PowerPoint and Excel take citations as plain text: no fields to update.
  const textOnly = [office.HostType.PowerPoint, office.HostType.Excel].includes(host);
  if (![office.PlatformType.PC, office.PlatformType.Mac].includes(platform)
    || !(textOnly || (host === office.HostType.Word && office.context.requirements.isSetSupported("WordApi", "1.5")))) {
    welcome.dataset.refused = "";
    welcome.textContent = words.desktop;
    return;
  }

  // What a citation goes after: in Excel, the cell's own text, which the
  // citation joins rather than replaces.
  const selectedText = () => new Promise((resolve) => office.context.document.getSelectedDataAsync(
    office.CoercionType.Text, (result) => resolve(result.status === office.AsyncResultStatus.Succeeded ? String(result.value ?? "") : "")));
  // PowerPoint does not say where the cursor is (it reports a word next to
  // it), so a citation is spaced once it is in: found by comparing the
  // shape's text before and after, where PowerPoint may have added a space
  // of its own. PowerPoint leaves what went in selected, where the next
  // insert would replace it, so the cursor moves past it.
  const shapeText = (context) => {
    const shapes = context.presentation.getSelectedShapes();
    shapes.load("items/textFrame/textRange/text");
    return shapes;
  };
  const slide = async () => {
    if (!office.context.requirements.isSetSupported("PowerPointApi", "1.5")) return { before: "", keep: "" };
    const was = await globalThis.PowerPoint.run(async (context) => {
      const shapes = shapeText(context);
      await context.sync();
      return shapes.items.length === 1 ? shapes.items[0].textFrame.textRange.text : null;
    }).catch(() => null);
    const settle = async (inserted, { space = true } = {}) => globalThis.PowerPoint.run(async (context) => {
      const shapes = shapeText(context);
      await context.sync();
      if (shapes.items.length !== 1) return;
      const now = shapes.items[0].textFrame.textRange;
      // PowerPoint keeps a line break as one character of its own.
      const lines = (value) => value.replace(/[\r\v\u2028]/g, "\n");
      const text = lines(now.text);
      // With no text box selected, PowerPoint made one for the citation.
      const old = lines(was ?? "");
      const put = lines(inserted);
      let at = -1;
      let added = false;
      for (let from = text.indexOf(put); from >= 0 && at < 0; from = text.indexOf(put, from + 1)) {
        const end = from + put.length;
        for (const lead of [0, 1]) {
          for (const trail of [0, 1]) {
            if (at >= 0 || from < lead || (lead && text[from - 1] !== " ") || (trail && text[end] !== " ")) continue;
            if (text.slice(0, from - lead) + text.slice(end + trail) === old) {
              at = from;
              added = lead === 1;
            }
          }
        }
      }
      if (at < 0) return;
      const end = at + put.length;
      const spaced = space && !added && at > 0 && spaceAfter(text.slice(0, at));
      if (spaced) {
        now.getSubstring(at - 1, 1).text = `${now.text[at - 1]} `;
        await context.sync();
      }
      now.getSubstring(end + (spaced ? 1 : 0), 0).setSelected();
      await context.sync();
    }).catch(() => {});
    return { before: "", keep: "", settle };
  };
  const around = host === office.HostType.Excel
    ? async () => {
      const cell = await selectedText();
      // A range of cells comes back with tabs and new lines; only one cell is joined.
      const keep = /[\t\n]/.test(cell) ? "" : cell;
      return { before: keep, keep };
    }
    : slide;
  const plain = { rows: host === office.HostType.Excel, nowhere: words.nowhere, unsaved: words.unsaved, around };
  const withWord = textOnly ? async (callback) => callback(textDocument(office, plain))
    : (callback) => word.run((context) => callback(wordDocument(context)));
  const fields = (params) => rpc("fields", params);
  const style = get("style");
  const newStyle = () => {
    const typed = (style.control?.value ?? "").trim();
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

  rpc("styles", { limit: 100 }).then(({ styles, locales = [] }) => {
    const languages = get("language-options");
    for (const { tag, english } of [...locales].sort((a, b) => a.english.localeCompare(b.english))) {
      const option = element("fluent-option", null, english);
      option.setAttribute("value", tag);
      languages.append(option);
    }
    const list = get("style-options");
    for (const { id, title, curated } of styles) {
      if (!curated || id === "apa") continue;
      const option = element("fluent-option", null, title);
      option.setAttribute("value", id);
      list.append(option);
    }
  }).catch(() => {
    // The field still accepts a style ID when the catalogue is unavailable.
  }).finally(() => listCitations().catch(() => {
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

  // A locator of any kind CSL knows, as Zotero's dialog offers.
  function locatorControl(initial) {
    const box = element("div", "locator");
    const term = element("fluent-dropdown", "locator-term");
    term.setAttribute("size", "small");
    term.setAttribute("aria-label", words.locator);
    const list = element("fluent-listbox");
    for (const [value, label] of Object.entries(words.terms)) {
      const option = element("fluent-option", null, label);
      option.setAttribute("value", value);
      list.append(option);
    }
    term.append(list);
    const value = element("fluent-text-input", "locator-value");
    value.setAttribute("control-size", "small");
    value.setAttribute("autocomplete", "off");
    box.append(term, value);
    const set = (locator) => {
      const chosen = locator?.term in words.terms ? locator.term : "page";
      for (const option of term.querySelectorAll("fluent-option")) option.selected = option.value === chosen;
      value.value = locator?.value ?? "";
    };
    const read = () => {
      const text = (value.value ?? "").trim();
      return text ? { term: term.value || "page", value: text } : null;
    };
    set(initial);
    return { box, set, read, value, label: (title) => value.setAttribute("aria-label", words.locatorFor(title)) };
  }
  const locatorText = ({ term, value }) => term === "page" ? `p. ${value}` : `${(words.terms[term] ?? term).toLowerCase()} ${value}`;

  function recordRow(node, { title, authors = [], year, csl, summary }, { details = false, count = 0 } = {}) {
    const byline = element("span", "byline");
    byline.append(element("span", "row-meta", [summary ?? authors.join(", "), count > 1 && words.citedTimes(count)].filter(Boolean).join(" · ")));
    if (year != null) byline.append(element("span", "row-year", year));
    node.replaceChildren(element("span", "row-title", title || words.untitled), byline);
    if (!details) return;
    // Shown for the selected result only.
    const { source, doi, abstract, tags } = about(csl);
    const more = element("span", "row-details");
    if (source) more.append(element("span", "row-meta", source));
    if (doi) more.append(element("span", "row-meta row-doi", `doi:${doi}`));
    if (abstract) more.append(element("span", "row-abstract", abstract));
    if (tags.length) {
      const list = element("span", "row-tags");
      list.append(...tags.slice(0, 8).map((tag) => element("span", "tag", tag)));
      more.append(list);
    }
    if (more.childElementCount) node.append(more);
  }

  function searchBox(label) {
    const box = get("search-box").content.firstElementChild.cloneNode(true);
    box.setAttribute("placeholder", label);
    const clear = box.querySelector("fluent-button");
    clear.setAttribute("aria-label", words.clearSearch);
    clear.title = words.clearSearch;
    return box;
  }

  let citedInDocument = [];
  // The main search and in-place swaps share the same keyboard and selection rules.
  function picker(box, list, empty, { choose, add, highlight, read, lookup = false, chooseOnClick = false }) {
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
      highlight?.(Boolean(row), row ? results[index] : null);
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
      if (!query) {
        read?.(null);
        return;
      }
      const request = version;
      const current = () => version === request && input.isConnected;
      timer = setTimeout(async () => {
        try {
          const { matches, shorthand, missing } = await search(query, citedInDocument, Boolean(read));
          if (!current()) return;
          read?.(shorthand);
          results = !matches.length && missing && lookup
            ? [{ lookup: missing, title: words.lookUp(missing), authors: [words.online] }]
            : matches;
          rows = results.map((match, index) => {
            const row = element("div", "choice");
            row.id = `${list.id}-${index}`;
            row.setAttribute("role", "option");
            row.setAttribute("aria-selected", "false");
            recordRow(row, match, { details: true });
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
        if (rows[selected]) (add && (event.metaKey || event.ctrlKey) ? add : choose)(results[selected]);
      } else if (rows.length && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
        event.preventDefault();
        const step = event.key === "ArrowDown" ? 1 : -1;
        select(Math.max(0, Math.min(rows.length - 1, selected + step)), true);
      } else if (event.key === "Escape" && input.value) {
        event.preventDefault();
        clearQuery();
      }
    });
    return { selected: () => rows[selected] && results[selected], reset, clear: clearQuery };
  }

  function report({ written, kept, changed }) {
    const parts = [words.writeResult(written)];
    if (kept.length) parts.push(words.kept(kept.length));
    if (changed.length) parts.push(words.changed);
    // A citation that appears in the document needs no banner.
    if (written && !kept.length && !changed.length) return tell("");
    tell(parts.join(" "), kept.length || changed.length ? "warning" : "info");
  }

  // Text typed before the citation, such as a quotation, goes when the citation is refused.
  async function write(command, values = {}, before) {
    const result = await withWord(async (doc) => {
      const typed = before ? await doc.type(before) : null;
      try {
        return await run(command, { style: newStyle(), defaultStyle: true, ...values }, doc, fields);
      } catch (error) {
        await typed?.remove();
        throw error;
      }
    });
    // What the library holds, not a lookup cited without saving, teaches search.
    const cited = (values.references ?? []).filter(({ id, record }) => id && !record).map(({ id }) => id);
    if (command === "insert" && result.written && !result.changed.length && cited.length) {
      void rpc("record-citation", { items: cited }).catch(() => {});
    }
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
    // Fluent adds the menu's text field on its next update, which a start
    // on the Document tab can beat; the field then shows the selected option.
    if (style.control) style.control.value = option.text;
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
      if (!result.changed.length) tell(words.restyled(style.control.value), "info");
    });
  });

  const insert = get("insert");
  const add = get("insert-form");
  const results = get("results");
  const query = searchBox(words.searchLibrary);
  query.id = "query";
  get("library-search").append(query);
  // A citation can hold several references, each with its own page, text
  // around it and author shown or omitted, as in Zotero's citation dialog.
  const addButton = get("add");
  const more = get("more");
  const options = get("options");
  const omitAuthor = get("omit-author");
  const basket = [];
  const commandKey = platform === office.PlatformType.Mac ? "\u2318" : "Ctrl";
  addButton.title = words.addTip(commandKey);
  get("start-keys").replaceChildren(
    element("kbd", null, "Enter"), words.startInsert, page.createElement("br"),
    element("kbd", null, `${commandKey}+Enter`), words.startAdd,
  );
  // The works this document already cites, one click from citing again, as in Zotero's citation dialog.
  function showCited(listed) {
    const counts = new Map();
    for (const { csl } of listed.flatMap((citation) => citation.items)) {
      if (!csl?.title) continue;
      const work = match({ csl });
      const key = `${work.title}\u0000${work.year ?? ""}`;
      const seen = counts.get(key);
      if (seen) seen.count += 1;
      else counts.set(key, { work, count: 1 });
    }
    const works = [...counts.values()];
    get("cited-items").replaceChildren(...works.map(({ work, count }) => {
      const row = element("li");
      const pick = button("subtle", null, () => {
        query.value = work.title;
        query.control.dispatchEvent(new Event("input", { bubbles: true }));
        query.control.focus({ preventScroll: true });
      });
      pick.className = "list-button";
      pick.title = words.citeAgain(work.title);
      const copy = element("span", "row-copy");
      recordRow(copy, work, { count });
      pick.append(copy);
      row.append(pick);
      return row;
    }));
    get("cited").hidden = !works.length;
    referenceList.hidden = !textOnly || !works.length;
  }
  // An untouched Fluent input has no value yet.
  const typed = (id) => (get(id).value ?? "").trim();
  const citeLocator = locatorControl(null);
  get("locator").append(citeLocator.box);
  const details = (selected) => ({
    id: selected.id,
    title: selected.title || [selected.authors?.join(", "), selected.year].filter(Boolean).join(", ") || words.untitled,
    record: selected.record,
    locator: citeLocator.read(),
    prefix: typed("prefix"),
    suffix: typed("suffix"),
    suppressAuthor: omitAuthor.checked,
  });
  function clearDetails() {
    for (const id of ["prefix", "suffix"]) get(id).value = "";
    citeLocator.set(null);
    omitAuthor.checked = false;
    filled = {};
  }
  function showBasket() {
    get("basket-items").replaceChildren(...basket.map((reference, index) => {
      const row = element("li", "basket-item");
      const copy = element("span", "row-copy");
      const note = [reference.prefix, reference.locator && locatorText(reference.locator), reference.suffix,
        reference.suppressAuthor && words.authorOmitted].filter(Boolean).join(" · ");
      copy.append(element("span", "row-title", reference.title));
      if (note) copy.append(element("span", "row-meta", note));
      const remove = button("subtle", null, () => {
        basket.splice(index, 1);
        showBasket();
        query.control.focus({ preventScroll: true });
      });
      remove.setAttribute("icon-only", "");
      remove.setAttribute("size", "small");
      remove.setAttribute("aria-label", words.remove(reference.title));
      remove.title = words.remove(reference.title);
      remove.append(icon("dismiss"));
      row.append(copy, remove);
      return row;
    }));
    get("basket").hidden = !basket.length;
    insert.disabled = !basket.length && !library.selected();
  }
  // A "Look Up" row becomes the looked-up reference when it is used.
  const resolved = (selected) => selected?.lookup ? lookUp(selected.lookup) : selected;
  function addToCitation(selected) {
    if (!selected) return;
    void perform(addButton, async () => {
      basket.push(details(await resolved(selected)));
      clearDetails();
      library.clear();
      showBasket();
    });
  }
  // What the search read off the query ("see Vale 2024 p. 41") fills the
  // locator and the text before, until the query stops saying it.
  let filled = {};
  function readTyped(shorthand) {
    const locator = shorthand?.locator?.locator;
    if (locator) citeLocator.set(locator);
    else if (filled.locator) citeLocator.set(null);
    if (shorthand?.prefix) get("prefix").value = shorthand.prefix;
    else if (filled.prefix) get("prefix").value = "";
    filled = { locator: Boolean(locator), prefix: Boolean(shorthand?.prefix) };
    if (shorthand?.prefix && options.hidden) more.click();
  }
  const library = picker(query, results, get("search-empty"), {
    lookup: true,
    choose: () => add.requestSubmit(),
    add: addToCitation,
    read: readTyped,
    highlight: (selected, match) => {
      insert.disabled = !selected && !basket.length;
      addButton.disabled = !selected;
      offerPdf(match);
    },
  });
  addButton.addEventListener("click", () => addToCitation(library.selected()));
  more.addEventListener("click", () => {
    options.hidden = !options.hidden;
    more.setAttribute("aria-expanded", String(!options.hidden));
    more.querySelector("use").setAttribute("href", `#icon-chevron-${options.hidden ? "down" : "up"}`);
  });
  // Text before the citation, such as a quotation, goes in first.
  async function insertCitation(before) {
    const chosen = await resolved(library.selected());
    await write("insert", { references: [...basket, ...(chosen ? [details(chosen)] : [])] }, before);
    basket.length = 0;
    clearDetails();
    showBasket();
  }
  // In PowerPoint and Excel, the works this file cites, at the cursor.
  const referenceList = get("reference-list");
  referenceList.addEventListener("click", () => void perform(referenceList, () => write("bibliography")));
  add.addEventListener("submit", (event) => {
    event.preventDefault();
    if (basket.length || library.selected()) void perform(insert, () => insertCitation());
  });

  // A reference's PDF, searched for words to cite or quote with their page,
  // without opening the PDF or the library.
  const findPdf = get("find-pdf");
  const pdfPanel = get("pdf");
  const pdfQuery = get("pdf-query");
  const passages = get("pdf-passages");
  let pdf = null;
  let pdfCheck;
  let pdfSearch;
  function offerPdf(match) {
    clearTimeout(pdfCheck);
    if (pdf?.match !== match) pdf = null;
    findPdf.hidden = !pdf;
    if (!match?.id || match.lookup || pdf) return;
    pdfCheck = setTimeout(async () => {
      try {
        const { attachments } = await rpc("attachments", { item: { by: "id", value: match.id } });
        const found = attachments.find((file) => file.media_type === "application/pdf" && file.text === "available");
        if (found && library.selected() === match) {
          pdf = { match, attachment: found.id };
          findPdf.hidden = false;
        }
      } catch {
        // A reference whose files cannot be read offers no PDF.
      }
    }, searchDelay);
  }
  function closePdf() {
    pdfPanel.hidden = true;
    query.control.focus({ preventScroll: true });
  }
  findPdf.addEventListener("click", () => {
    if (!pdf) return;
    get("pdf-reference").textContent = pdf.match.title || words.untitled;
    pdfQuery.value = "";
    passages.replaceChildren();
    get("pdf-empty").hidden = true;
    pdfPanel.hidden = false;
    pdfQuery.control.focus({ preventScroll: true });
  });
  get("pdf-back").addEventListener("click", closePdf);
  pdfPanel.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      closePdf();
    }
  });
  // The whole sentence around the words found; where the passage cuts it off,
  // it ends at the last whole word with an ellipsis.
  function sentence(text, at, length) {
    const start = Math.max(...[". ", "! ", "? ", "…"].map((end) => {
      const found = text.lastIndexOf(end, at - 1);
      return found < 0 ? 0 : found + end.length;
    }));
    const ends = [".", "!", "?", "…"].map((end) => text.indexOf(end, at + length)).filter((found) => found >= 0);
    const end = ends.length ? Math.min(...ends) + 1 : text.length;
    const cut = start > 0 && text.slice(0, start).trim() === "…";
    const found = `${cut ? "…" : ""}${text.slice(start, end).trim()}`;
    return found.endsWith("…") ? `${found.slice(0, found.lastIndexOf(" ", found.length - 2)).trim()}…` : found;
  }
  function passageRow({ text, quote, cite_page: printed, pdf_page: physical }) {
    const row = element("li", "passage");
    row.append(element("span", "row-meta", printed ? words.printedPage(printed) : words.pdfPage(physical)));
    // The sentence that holds the words, with them marked; the whole passage on hover.
    const body = element("span", "passage-text");
    body.title = text;
    const at = Math.max(text.toLowerCase().indexOf(quote.toLowerCase()), 0);
    const shown = sentence(text, at, quote.length);
    const mark = shown.toLowerCase().indexOf(quote.toLowerCase());
    if (mark < 0) body.textContent = shown;
    else body.append(shown.slice(0, mark), element("mark", null, shown.slice(mark, mark + quote.length)), shown.slice(mark + quote.length));
    const actions = element("div", "passage-actions");
    // Ibis confirms the words are on that page of the PDF, and says when the
    // printed page is unknown, before anything is written.
    const use = (quoting) => () => void perform(insert, async () => {
      const found = await rpc("quote", {
        attachment: pdf.attachment,
        quote: quoting ? shown.replace(/^…|…$/g, "") : quote,
        pdf_page: physical,
      });
      citeLocator.set({ term: "page", value: String(found.cite_page ?? found.pdf_page) });
      pdfPanel.hidden = true;
      await insertCitation(quoting ? `“${shown.startsWith("…") ? "…" : ""}${found.quote}${shown.endsWith("…") ? "…" : ""}”` : null);
      if (found.notice) tell(found.notice, "warning");
    });
    // The whole page as text, to read around the words without opening the PDF.
    const preview = element("div", "page-text");
    preview.hidden = true;
    const toggle = button("subtle", words.showPage, async () => {
      if (!preview.hidden) {
        preview.hidden = true;
        toggle.textContent = words.showPage;
        return;
      }
      if (!preview.childNodes.length) {
        // The page as the PDF draws it where Ibis can, else as text. Papers
        // set notes, captions and tables small, so the page is drawn wide
        // enough to read at full size, and a click zooms in and out.
        const image = await rpc("page-image", { attachment: pdf.attachment, pdf_page: physical, width: 1600 }).catch(() => null);
        if (image?.png_base64) {
          const picture = element("img", "page-image");
          picture.src = `data:image/png;base64,${image.png_base64}`;
          picture.alt = words.pdfPage(physical);
          picture.title = words.zoomPage;
          picture.addEventListener("click", (event) => {
            const zoomed = preview.classList.toggle("zoomed");
            // Zoomed, each image pixel takes one screen pixel.
            picture.style.inlineSize = zoomed ? `${picture.naturalWidth / Math.max(1, devicePixelRatio)}px` : "";
            if (!zoomed) return;
            // Keep the spot that was clicked in view.
            const { left, top, width, height } = picture.getBoundingClientRect();
            const across = (event.clientX - left) / width;
            const down = (event.clientY - top) / height;
            preview.scrollLeft = across * picture.scrollWidth - preview.clientWidth / 2;
            preview.scrollTop = down * picture.scrollHeight - preview.clientHeight / 2;
          });
          picture.tabIndex = 0;
          picture.addEventListener("keydown", (event) => {
            if (event.key !== "Enter" && event.key !== " ") return;
            event.preventDefault();
            const { left, top, width, height } = picture.getBoundingClientRect();
            picture.dispatchEvent(new MouseEvent("click", { clientX: left + width / 2, clientY: top + height / 2 }));
          });
          preview.classList.add("as-image");
          preview.append(picture);
        }
      }
      if (!preview.childNodes.length) {
        try {
          const { pages } = await rpc("read", { attachment: pdf.attachment, first_page: physical, last_page: physical });
          const lines = (pages[0]?.text ?? "").split("\n").map((line) => line.trim()).filter(Boolean);
          preview.append(...lines.map((line) => {
            const paragraph = element("p");
            const found = line.toLowerCase().indexOf(quote.toLowerCase());
            if (found < 0) paragraph.textContent = line;
            else paragraph.append(line.slice(0, found), element("mark", null, line.slice(found, found + quote.length)), line.slice(found + quote.length));
            return paragraph;
          }));
        } catch (error) {
          showError(error);
          return;
        }
      }
      preview.hidden = false;
      toggle.textContent = words.hidePage;
      preview.querySelector("mark")?.scrollIntoView({ block: "nearest" });
    });
    toggle.setAttribute("size", "small");
    toggle.classList.add("page-toggle");
    actions.append(toggle);
    for (const [label, before] of [[words.quote, true], [words.cite, false]]) {
      const action = button("subtle", label, use(before));
      action.setAttribute("size", "small");
      action.title = `${label}: ${printed ? words.printedPage(printed) : words.pdfPage(physical)}`;
      actions.append(action);
    }
    row.append(body, actions, preview);
    return row;
  }
  pdfQuery.addEventListener("input", () => {
    clearTimeout(pdfSearch);
    const words_ = (pdfQuery.value ?? "").trim();
    const attachment = pdf?.attachment;
    passages.replaceChildren();
    get("pdf-empty").hidden = true;
    if (!words_ || !attachment) return;
    pdfSearch = setTimeout(async () => {
      try {
        const answer = await rpc("find", { attachment, query: words_ });
        if ((pdfQuery.value ?? "").trim() !== words_) return;
        passages.replaceChildren(...answer.passages.map(passageRow));
        get("pdf-empty").textContent = words.pdfNothing;
        get("pdf-empty").hidden = Boolean(answer.passages.length);
      } catch (error) {
        showError(error);
      }
    }, searchDelay);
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
      const initial = original.locator
        ? { term: original.label.trim().replaceAll(" ", "-"), value: String(original.locator) }
        : null;
      const reference = element("div", "reference");
      const title = element("span", "row-title", original.title || (original.missing ? words.missing : words.untitled));
      const locator = locatorControl(initial);
      let replacement;
      changes.push(() => {
        const now = locator.read();
        if (!replacement && JSON.stringify(now) === JSON.stringify(initial)) return null;
        return { index, item: replacement?.id, locator: now, missing: original.missing };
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
            locator.label(title.textContent);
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
      locator.label(title.textContent);
      reference.append(title, swap, locator.box);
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
    citedInDocument = [...new Set(listed.flatMap(({ items }) => items.flatMap(({ reference }) => reference ? [reference] : [])))].slice(0, 4096);
    // Long documents read best under their own headings.
    const { headings, under } = listed.length ? await withWord((doc) => doc.sections()) : { headings: [] };
    showCited(listed);
    await readStyle();
    await readLanguage();
    unlinkButton.hidden = !canUnlink || !listed.length;
    closeEditor?.();
    const rows = listed.map((citation, index) => {
      const row = element("li", "citation");
      const name = citation.text || words.emptyCitation;
      const titles = citation.items.map((item) => item.title || (item.missing ? words.missing : words.untitled));
      const toggle = button("subtle", null, () => {
        const wasOpen = toggle.getAttribute("aria-expanded") === "true";
        closeEditor?.();
        if (wasOpen) return;
        // The citation shows in the text as it opens here; one Word has moved stays where it is.
        void withWord((doc) => doc.reveal(citation.id)).catch(() => {});
        if (citation.items.length) editCitation(citation, row, toggle);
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
    const groups = [];
    listed.forEach(({ id }, index) => {
      const at = headings.length ? under[id] ?? -1 : -1;
      if (groups.at(-1)?.at !== at) groups.push({ at, rows: [] });
      groups.at(-1).rows.push(rows[index]);
    });
    citationList.replaceChildren(...groups.flatMap(({ at, rows: grouped }) => {
      if (at < 0) return grouped;
      const section = element("li", "section");
      const list = element("ul", "rows");
      list.append(...grouped);
      section.append(element("h3", "section-title", headings[at].text || words.untitledHeading), list);
      return [section];
    }));
    get("document-empty").hidden = Boolean(rows.length);
  }

  // Zotero keeps the citation language with the style in the document.
  const language = get("language");
  let shownLanguage = "";
  async function readLanguage() {
    shownLanguage = (await withWord(documentLanguage)) ?? "";
    for (const option of language.options) option.selected = option.value === shownLanguage;
  }
  language.addEventListener("change", () => {
    const locale = language.value ?? "";
    if (locale === shownLanguage) return;
    void perform(language, async () => {
      const result = await withWord((doc) => run("language", { style: newStyle(), locale: locale || null }, doc, fields));
      await listCitations();
      report(result);
    });
  });

  // Field.unlink needs WordApiDesktop 1.4; older Word shows no Unlink.
  const canUnlink = office.context.requirements.isSetSupported("WordApiDesktop", "1.4");
  const unlinkButton = get("unlink");
  const unlinkDialog = get("unlink-dialog");
  unlinkButton.addEventListener("click", () => unlinkDialog.show());
  get("unlink-cancel").addEventListener("click", () => unlinkDialog.hide());
  get("unlink-confirm").addEventListener("click", () => {
    unlinkDialog.hide();
    void perform(unlinkButton, async () => {
      await withWord(unlink);
      await listCitations();
      tell(words.unlinked);
    }, () => get("bibliography"));
  });

  // The works this document cites, as a file's text on the clipboard. The
  // clipboard takes a promise in the click itself: Safari's web views allow a
  // copy only while the click is still being handled.
  const exportButton = get("export");
  for (const choice of get("export-menu").querySelectorAll("fluent-menu-item")) {
    choice.addEventListener("click", () => {
      const format = choice.textContent.trim();
      let count = 0;
      const text = withWord(citations).then(async (listed) => {
        const records = citedRecords(listed);
        count = records.length;
        if (!count) throw new Error(words.nothingCited);
        const answer = await rpc("records", { records, output: { kind: "preset", name: choice.dataset.format } });
        return answer.text;
      });
      void perform(exportButton, async () => {
        try {
          await navigator.clipboard.write([new ClipboardItem({ "text/plain": text.then((value) => new Blob([value], { type: "text/plain" })) })]);
        } catch (error) {
          // A refusal of the work itself says why; a refusal of the clipboard says so.
          await text;
          throw new Error(words.notCopied, { cause: error });
        }
        tell(words.copied(format, count), "info");
      });
    });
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
    // The list and its count say what was found.
    if (!found.matches.length) tell(words.noClues);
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
    tell(result.changed.length ? `${message} ${words.changed}` : message, result.changed.length ? "warning" : "info");
  }, () => find));

  function open(tab) {
    if (busy || !tab || tab === activeTab) return;
    activeTab = tab;
    rememberView(page, tab.id);
    // A note on what just happened belongs to the tab it happened on; a warning stays.
    if (status.getAttribute("intent") === "info") tell("");
    if (tab.id === "tab-document") void perform(read, listCitations, () => tab);
  }

  tablist.addEventListener("change", (event) => open(event.detail));
  if (textOnly) {
    // One view: the Document and Placeholders tabs work on Word's fields.
    get("tab-document").hidden = get("tab-clues").hidden = tablist.hidden = true;
    get("cited-title").textContent = words.citedInFile;
    get("search-hint").append(element("p", "plain-note", words.plainText));
  }
  // Office runs the shortcut in shortcuts.json where it shares the pane's runtime.
  if (office.context.requirements.isSetSupported("SharedRuntime", "1.1")) {
    const mac = platform === office.PlatformType.Mac;
    get("search-hint").append(element("p", "plain-note", words.shortcut(mac ? "\u2303\u2325\u2318I" : "Ctrl+Alt+Shift+I")));
    office.actions.associate("ShowIbis", async () => {
      await office.addin.showAsTaskpane();
      if (!tablist.hidden) tablist.activeid = "tab-cite";
      query.focus();
    });
  }
  welcome.hidden = true;
  controls.hidden = false;
  const saved = get(readView(page));
  if (saved?.parentElement === tablist && !saved.hidden) tablist.activeid = saved.id;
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
