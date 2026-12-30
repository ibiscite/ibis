// SPDX-License-Identifier: MIT
import { bibliographyEditor, engineCall, leftToSettle, TimedOut, chosen, citations, citationsLost, citedRecords, citeClues, documentLanguage, documentOptions, documentStyle, findClues, findTyped, typedWords, typedReview, repairTyped, run, survey, unlink, WordActionError, workKey } from "./client.mjs";
import { spaceAfter, textDocument, document as wordDocument } from "./office.mjs";
import { afterRepair, zoomPage, excelSelection, sameItem, NothingAdded, citationValues, copyText, reviewCitations, watchQuery, paneRequest, sceneKey, numberedRows, pickerSession as engineSession } from "./session.mjs";
import { webDarkTheme, webLightTheme } from "./vendor/fluent-themes.mjs";

// The pane's words in the app's interface language, from the catalogue:
// `ibis word serve` writes this module for the language the app passes it.
import served, { direction, language as paneLanguage, picker as pickerWords, server, terms as servedTerms, timings } from "./words.mjs";

// The pane runs in Word's webview. Only fixed phase names and durations
// belong in its console, just as in the desktop command's timing lines.
async function timed(phase, work) {
  if (!timings) return work();
  const start = performance.now();
  try {
    return await work();
  } finally {
    console.info(`ibis operation=word-pane status=${phase} elapsed_ms=${Math.round(performance.now() - start)}`);
  }
}

/**
 * One of the pane's words, with each `{name}` in it filled in. A counted word
 * takes the form for its `count`'s plural category in the language that
 * formats it, or `other`.
 */
function fill(name, values = {}) {
  const word = served[name];
  const text = typeof word === "string" ? word : word.forms[new Intl.PluralRules(word.rules).select(values.count)] ?? word.forms.other;
  return text.replace(/\{(\w+)\}/g, (whole, key) => (key in values ? String(values[key]) : whole));
}

/** A word as text and elements, each `{name}` in it the element named, for `append`. */
function parts(name, nodes) {
  return served[name].split(/\{(\w+)\}/).map((part, index) => (index % 2 ? nodes[part] : part)).filter((part) => part !== "");
}

// A placeholder as the engine reads it, so its syntax stays as it is in every language.
const CLUE_EXAMPLE = "[cite: Rivera, marsh maps, p. 42]";

const words = {
  ...served,
  shortcut: (keys) => fill("shortcut", { keys }),
  pdfPage: (page) => fill("pdfPage", { page }),
  printedPage: (page) => fill("printedPage", { page }),
  citeAgain: (title) => fill("citeAgain", { title }),
  locatorFor: (title) => fill("locatorFor", { title }),
  terms: Object.fromEntries(servedTerms),
  picker: pickerWords,
  restyled: (title) => fill("restyled", { title }),
  restyledTracked: (title) => fill("restyledTracked", { title }),
  addTip: (key) => fill("addTip", { key }),
  remove: (title) => fill("remove", { title }),
  clueLocator: ({ term, value }) => term === "page" ? fill("printedPage", { page: value }) : `${(words.terms[term] ?? term).toLowerCase()} ${value}`,
  include: (clue) => fill("include", { clue }),
  typedInclude: (text) => fill("typedInclude", { text }),
  typedChanges: (count) => count ? fill("typedChanges", { count }) : served.typedNoChanges,
  typedRepair: (count) => fill("typedRepair", { count }),
  typedSays: (text) => fill("typedSays", { text }),
  typedOther: (count) => fill("typedOther", { count }),
  typedRepaired: (count) => fill("typedRepaired", { count }),
  typedDoubts: {
    unread: served.typedDoubtUnread,
    several: served.typedDoubtSeveral,
    "not-listed": served.typedDoubtNotListed,
    "no-list": served.typedDoubtNoList,
    spelling: served.typedDoubtSpelling,
    letter: served.typedDoubtLetter,
    "page-or-year": served.typedDoubtPageOrYear,
    differs: served.typedDoubtDiffers,
    ambiguous: served.typedDoubtAmbiguous,
    quoted: served.typedDoubtQuoted,
    "not-in-library": served.typedDoubtNotInLibrary,
  },
  invalidClue: {
    "empty-reference": served.invalidClueEmptyReference,
    "too-long": served.invalidClueTooLong,
    "too-many-references": served.invalidClueTooManyReferences,
  },
  refusals: {
    "no-style": served.refusalNoStyle,
    "unknown-style": served.refusalUnknownStyle,
    "unreadable-prefs": served.refusalUnreadablePrefs,
    "unreadable-field": served.refusalUnreadableField,
    "zotero-confirmation": served.refusalZoteroConfirmation,
    "second-bibliography": served.refusalSecondBibliography,
    "same-id": served.refusalSameId,
    reference: served.refusalReference,
    "another-work": served.refusalAnotherWork,
    citation: served.refusalCitation,
    "locator-not-printed": served.refusalLocatorNotPrinted,
    "style-cannot-write": served.refusalStyleCannotWrite,
    stalled: served.refusalStalled,
    "too-large": served.refusalTooLarge,
  },
  citedTimes: (count) => fill("citedTimes", { count }),
  copied: (format, count) => fill("copied", { format, count }),
  ready: (count, total) => fill("cluesReady", { count, total }),
  cluesCited: (count) => fill("cluesCited", { count }),
  writeResult: (count) => count ? fill("updatesMade", { count }) : served.noUpdates,
  kept: (count) => fill("keptEdited", { count }),
  keptHeld: (count) => fill("keptHeld", { count }),
};

const savedView = "ibis-word-view";
const reconnected = "ibis-word-reconnected";
const searchDelay = 150;

async function rpc(method, params, budget) {
  let failure = words.unavailable;
  let kind;
  try {
    const { response, answer } = await engineCall(method, params, (signal) => paneRequest(server, method, params, signal), failure, budget);
    if (response.ok && answer.ok) return answer.data;
    kind = answer.error;
    if (kind === "timed-out") throw new TimedOut(failure);
    // Ibis restarted, perhaps updated, since this pane loaded: load it again
    // from the new server rather than show its refusals.
    if (kind === "restarted") {
      try {
        sessionStorage.setItem(reconnected, "1");
      } catch {
        // Without storage the pane still reloads, only without the note.
      }
      location.reload();
    }
    if (kind === "library") failure = words.noLibrary;
  } catch (error) {
    if (error instanceof TimedOut) throw error;
    // A stopped server can fail before it sends a response.
  }
  throw Object.assign(new Error(failure), { kind });
}

/** One picker session over the pane server's /rpc. */
const pickerSession = (opening) => engineSession(opening, rpc, words.unavailable, {
  follow: (session, signal) => paneRequest(server, "changes", { session }, signal),
});

/** The app the pane cites in, as the desktop pickers name it, for its format and history. */
function officeApp(office, host, platform) {
  const mac = platform === office.PlatformType.Mac;
  if (host === office.HostType.PowerPoint) return mac ? "com.microsoft.Powerpoint" : "powerpnt.exe";
  if (host === office.HostType.Excel) return mac ? "com.microsoft.Excel" : "excel.exe";
  return mac ? "com.microsoft.Word" : "winword.exe";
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
  let appliedTheme, followsSystem;
  function applyTheme(theme) {
    const background = luminance(theme?.bodyBackgroundColor);
    const foreground = luminance(theme?.bodyForegroundColor);
    followsSystem = background == null;
    const dark = followsSystem ? systemDark.matches
      : foreground == null || background === foreground ? background < 0.179 : background < foreground;
    const next = dark ? "dark" : "light";
    if (next === appliedTheme) return;
    appliedTheme = page.documentElement.dataset.theme = next;
    globalThis.Fluent.setTheme(dark ? webDarkTheme : webLightTheme);
  }
  let reported;
  // Windows can change Office colours without sending OfficeThemeChanged.
  function refreshTheme(theme = office.context?.officeTheme) {
    const now = JSON.stringify(theme ?? null);
    if (now === reported) return false;
    reported = now;
    applyTheme(theme);
    return true;
  }
  refreshTheme();
  systemDark.addEventListener("change", () => {
    // Word for Mac follows the system but keeps reporting the theme it opened with.
    if (!refreshTheme() && (followsSystem || platform === office.PlatformType.Mac)) applyTheme(undefined);
  });
  page.defaultView.addEventListener("focus", () => refreshTheme());
  page.addEventListener("visibilitychange", () => refreshTheme());
  const themeChanged = office.EventType?.OfficeThemeChanged;
  if (themeChanged) {
    try {
      office.context.document?.addHandlerAsync?.(themeChanged, (event) => refreshTheme(event.officeTheme));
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
    ? () => excelSelection(office, words.nowhere)
    : slide;
  const plain = { rows: host === office.HostType.Excel, nowhere: words.nowhere, unsaved: words.unsaved, around };
  const withWord = textOnly ? async (callback) => callback(textDocument(office, plain))
    : (callback) => word.run((context) => callback(wordDocument(context, (request) => rpc("placement", request), steps)));
  const fields = (params) => rpc("fields", params);
  const steps = (message) => rpc("edit", message);
  const style = get("style");
  const unlistedStyle = (id) => /^custom-[0-9a-f]{32}$/.test(id) ? words.missingStyle : id;
  let defaultStyle = words.defaultStyle;
  const newStyle = () => {
    const typed = (style.control?.value ?? "").trim();
    return (typed === style.displayValue ? style.value : typed) || defaultStyle;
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
    if (event.key === "Enter" && !event.isComposing && event.keyCode !== 229) event.preventDefault();
  });
  const tablist = get("tabs");
  const views = get("views");
  let activeTab;
  let busy = false;
  // A click that brings the pane forward can start a refresh. Redrawing under
  // the pointer would swap the pressed button for a new one and lose the
  // click, so a redraw waits until the press ends.
  let pressing = null;
  page.addEventListener("pointerdown", () => {
    if (pressing) return;
    let done;
    const press = pressing = new Promise((resolve) => { done = resolve; });
    const release = () => setTimeout(() => {
      if (pressing === press) pressing = null;
      done();
    });
    page.addEventListener("click", release, { capture: true, once: true });
    page.addEventListener("pointercancel", release, { capture: true, once: true });
    // A press that ends outside the pane sends no click.
    setTimeout(release, 1500);
  }, { capture: true });
  const settled = () => pressing ?? Promise.resolve();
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

  rpc("styles", { limit: 100 }).then(({ styles, locales = [], installed = [], defaultStyle: saved }) => {
    defaultStyle = saved ?? defaultStyle;
    const languages = get("language-options");
    for (const { tag, english } of [...locales].sort((a, b) => a.english.localeCompare(b.english))) {
      const option = element("fluent-option", null, english);
      option.setAttribute("value", tag);
      languages.append(option);
    }
    const list = get("style-options");
    for (const { id, title } of [...styles, ...installed]) {
      const option = element("fluent-option", null, title);
      option.setAttribute("value", id);
      option.selected = id === (shownStyle ?? defaultStyle);
      list.append(option);
    }
    if (!shownStyle && !style.options.some(({ value }) => value === defaultStyle)) {
      const custom = style.querySelector("fluent-option[freeform]");
      custom.value = defaultStyle;
      custom.textContent = unlistedStyle(defaultStyle);
      custom.selected = true;
    }
  }).catch(() => {
    // The field still accepts a style ID when the catalogue is unavailable.
  }).finally(() => !closeEditor && listCitations(activeTab?.id === "tab-document").catch(() => {
    // Word may not be ready yet; the next list of citations reads it.
  }));

  const corrections = new Map();
  function tell(message, tone = "info") {
    if (message) {
      status.setAttribute("intent", tone);
      status.querySelector("use").setAttribute("href", `#icon-${tone}`);
    }
    status.hidden = !message;
    corrections.clear();
    get("status-text").textContent = message;
  }

  function errorMessage(error) {
    if (error?.word === "actionTracking") return words.actionTracking;
    if (error?.unconfirmed) return words.picker.unconfirmed;
    if (error instanceof NothingAdded) return words.nothingAdded;
    if (!(error instanceof WordActionError)) return error?.message || words.wordError;
    if (error.word === "actionFieldsRefused") {
      const message = words.refusals[error.values.reason] ?? words.didNotFinish;
      if (error.values.style && unlistedStyle(error.values.style) === error.values.style) return `${error.values.style} — ${message}`;
      const { citation } = error.values;
      return citation ? fill("refusalNamed", { message, citation }) : message;
    }
    return fill(error.word, error.values);
  }

  function showError(error) {
    tell(errorMessage(error), "error");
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
    const choices = entries => list.replaceChildren(...entries.map(([value, label]) => {
      const option = element("fluent-option", null, label);
      option.setAttribute("value", value);
      return option;
    }));
    choices(servedTerms);
    term.append(list);
    const value = element("fluent-text-input", "locator-value");
    value.setAttribute("control-size", "small");
    value.setAttribute("autocomplete", "off");
    box.append(term, value);
    const set = (locator, locators) => {
      if (locators) choices(locators.map(item => [item.term, item.name]));
      const chosen = locator?.term in words.terms ? locator.term : "page";
      for (const option of term.querySelectorAll("fluent-option")) option.selected = option.value === chosen;
      value.value = locator?.value ?? "";
    };
    const read = () => {
      const text = (value.value ?? "").trim();
      return text ? { term: term.value || "page", value: text } : null;
    };
    set(initial);
    return { box, set, read, value, term, label: (title) => value.setAttribute("aria-label", words.locatorFor(title)) };
  }

  // A work the document cites, or a placeholder's match: its title, then its people and year.
  function recordRow(node, { title, authors = [], year, summary }, { count = 0 } = {}) {
    const byline = element("span", "byline");
    byline.append(element("span", "row-meta", [summary ?? authors.join(", "), count > 1 && words.citedTimes(count)].filter(Boolean).join(" · ")));
    if (year != null) byline.append(element("span", "row-year", year));
    node.replaceChildren(element("span", "row-title", title || words.untitled), byline);
  }

  // A result as the desktop pickers draw it: the title, the people and venue
  // with the locator, why it matched, and the date at the end.
  function pickerRow(node, row, { added = false, note = null, highlighted = false } = {}) {
    const byline = [added && words.picker["in-citation"], row.bylines[0] ?? row.full_byline, note].filter(Boolean).join(" · ");
    const reasons = row.match_reasons.join(" · ");
    const text = element("span", "row-copy");
    if (row.sentence) {
      const match = element("span", "row-line", row.sentence.place + " ");
      for (const part of row.sentence.words) match.append(element(part.found ? "mark" : "span", null, part.text));
      text.append(match);
    }
    text.append(element("span", "row-title", row.title || words.untitled));
    if (byline || reasons) {
      const line = element("span", "row-line");
      if (byline) line.append(element("span", "row-meta", byline));
      if (reasons) line.append(element("span", "row-meta row-reason", reasons));
      text.append(line);
    }
    node.replaceChildren(icon("checkmark", "checked-indicator"), text);
    if (row.date_text) node.append(element("span", "row-year", row.date_text));
    node.title = [row.title, row.full_byline, reasons, row.citation_key].filter(Boolean).join("\n");
    if (highlighted && row.flag) {
      const flag = element("span", "row-flag");
      flag.append(icon("warning"), element("span", null, [row.flag.title, row.flag.line].filter(Boolean).join(" ")));
      node.append(flag);
    }
  }

  function searchBox(label) {
    const box = get("search-box").content.firstElementChild.cloneNode(true);
    box.setAttribute("placeholder", label);
    const clear = box.querySelector("fluent-button");
    clear.setAttribute("aria-label", words.clearSearch);
    clear.title = words.clearSearch;
    return box;
  }

  // The picker's search, rows and keys over one engine session. The Cite
  // view and Swap's search for a replacement draw the same rows.
  function pickerView(session, box, list, empty, {choose, chooseLabel, close, shown, write, written}) {
    const input = box.control;
    const clear = box.querySelector("fluent-button");
    let scene, pendingInput, catalog, pendingSpeech, menuTitle;
    const context = element("div", "picker-notes");
    const source = element("div", "picker-library row-meta");
    const notice = element("div", "picker-notes");
    const paused = new Set();
    const speech = element("div", "picker-speech");
    speech.setAttribute("role", "status");
    // A no-match card can offer recovery above the closest results.
    list.before(speech, source, notice, context, empty);
    function pauseReceipts() {
      for (const row of notice.children) {
        const say = Number(row.dataset.say);
        if (!row.querySelector("[data-action]")) continue;
        const hold = row.matches(":hover, :focus-within");
        if (hold === paused.has(say)) continue;
        if (hold) paused.add(say);
        else paused.delete(say);
        void press({touch:"pause-notice",say,paused:hold});
      }
    }
    for (const event of ["pointerover","pointerout","focusin","focusout"])
      notice.addEventListener(event, () => queueMicrotask(pauseReceipts));
    function announce(change) {
      if (!change) return;
      const speak = lines => speech.replaceChildren(lines.filter(Boolean).join(" "));
      const {citation, notice, hint, results} = change;
      if (citation.length || notice || hint) speak([...citation, notice, hint]);
      if (!results) return;
      const keep = results.keep_count && pendingSpeech?.query === input.value;
      const count = keep ? pendingSpeech.count : results.count;
      const delay = keep ? Math.max(0, pendingSpeech.until - performance.now()) : results.delay_ms;
      clearTimeout(pendingSpeech?.timer);
      pendingSpeech = {query:input.value, count, until:performance.now()+delay, timer:setTimeout(() => {
        if (pendingSpeech.query === input.value && (count || results.selection)) speak([count, results.selection]);
        pendingSpeech = undefined;
      }, delay)};
    }
    const filter = element("input", "query");
    filter.type = "search";
    filter.hidden = true;

    filter.addEventListener("input", event => {
      if (!event.isComposing) void press({touch: "filter", text: filter.value});
    });
    filter.addEventListener("keydown", event => {
      if (event.isComposing || event.keyCode === 229 || scene?.panel?.panel !== "menu") return;
      if (!["Enter", "Escape", "ArrowDown", "ArrowUp"].includes(event.key)) return;
      event.preventDefault();
      if (event.repeat || (event.key !== "Escape" && scene.panel.filter !== filter.value)) return;
      if (event.key === "Enter") {
        if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) void click(scene.panel.marked);
        return;
      }
      if (event.key === "Escape") return void click("escape");
      const enabled = scene.panel.groups.flatMap(group => group.buttons)
        .filter(id => scene.buttons.some(b => b.id === id && !b.off));
      const at = enabled.indexOf(scene.panel.marked) + (event.key === "ArrowUp" ? -1 : 1);
      if (enabled[at]) void press({touch: "mark", id: enabled[at]});
    });
    const rows = () => scene?.sections.flatMap(section => section.rows) ?? [];
    const press = (what, drawn = scene) => session.press(drawn, what).catch(showError);
    const click = (id, on, drawn = scene) => {
      if (id !== "escape" && drawn?.panel?.panel === "menu" && drawn.panel.filter !== filter.value) return;
      if (!id || busy || !drawn?.buttons.some(b => b.id === id && !b.off)) return;
      const what = {touch:"button", id, on};
      if (["cite", "cite-row", "again", "add"].includes(id)) {
        const trigger = choose ? box : id === "add" ? addButton : insert;
        return perform(trigger, async () => {
          const next = await session.act(drawn, what);
          if (next?.says[0]?.outside) showError(Error(next.says[0].outside));
        }, () => input);
      }
      return press(what, drawn);
    };
    function control(drawn, id, on, label) {
      const spec = drawn.buttons.find(b => b.id === id);
      if (!spec) return [];
      const node = button(id === drawn.main ? "primary" : "subtle", label ?? spec.label, event => {
        event.stopPropagation();
        void click(id, on, drawn);
      });
      node.type = "button";
      node.dataset.action = id;
      if (spec.symbol) node.prepend(icon(spec.symbol, "start"));
      node.disabled = !!spec.off;
      node.title = [spec.off ?? spec.description ?? spec.label,
        ...spec.keys.map(k => [...k.modifiers, k.key].join("+"))].join(" · ");
      if (spec.checked != null) node.setAttribute("aria-pressed", String(spec.checked));
      return [node];
    }
    function draw(next) {
      scene = next;
      const menu = scene.panel?.panel === "menu";
      box.hidden = menu;
      if (menu && (filter.hidden || menuTitle !== scene.panel.title)) {
        menuTitle = scene.panel.title;
        box.after(filter);
        filter.value = scene.panel.filter;
        filter.hidden = false;
        filter.setAttribute("aria-label", scene.panel.title);
        filter.placeholder = scene.panel.title;
        filter.focus();
      } else if (!menu && !filter.hidden) {
        filter.hidden = true;
        filter.remove();
        input.focus();
      }
      if (pendingInput !== undefined) {
        void session.type(pendingInput).catch(showError);
        pendingInput = undefined;
      }
      box.setAttribute("placeholder", scene.field.prompt);
      list.setAttribute("aria-busy", String(scene.searching));
      context.replaceChildren();
      const line = text => { if (text) context.append(element("div", "row-meta", text)); };
      const actions = ids => context.append(...ids.flatMap(id => control(next,id)));
      source.textContent = scene.library ?? "";
      list.closest("#cite, .swap-picker").dataset.textSize = scene.text_size;
      const active = notice.contains(page.activeElement) && page.activeElement.dataset.action;
      for (const id of paused) if (!scene.says.some(s => s.id === id)) paused.delete(id);
      notice.replaceChildren(...scene.says.map(say => {
        const row = element("div");
        row.dataset.say = say.id;
        row.append(element("div", null, say.text), ...[...say.buttons, say.close].flatMap(id => control(next,id)));
        return row;
      }));
      if (active) [...notice.querySelectorAll("[data-action]")].find(n => n.dataset.action === active)?.focus();
      pauseReceipts();
      announce(scene.announcement);
      if (scene.panel) {
        const panel = scene.panel;
        line(panel.title);
        line(panel.about);
        if (menu) {
          for (const group of panel.groups) {
            line(group.label);
            actions(group.buttons);
          }
          const selected = [...context.children].find(n => n.dataset.action === panel.marked);
          selected?.scrollIntoView({block:"nearest"});
          const sample = panel.preview?.sample;
          const citation = panel.preview?.citation?.text;
          if (sample && citation) {
            line(sample.before + (sample.note_mark ?? citation) + sample.after);
            if (sample.note_mark) line(sample.note_mark + " " + citation);
            line(sample.heading);
          } else line(citation);
          line(panel.preview?.entry?.text);
        } else if (panel.panel === "ask") {
          for (const paragraph of panel.text) context.append(element("div", "review-text", paragraph));
          line(panel.changes?.summary);
          for (const text of [panel.sends, panel.changes?.diff])
            if (text) context.append(element("pre", null, text));
          actions(panel.buttons);
        } else if (panel.panel === "paper") {
          const paper = panel.paper;
          [paper.heading,...paper.publication,paper.citation?.text,paper.entry?.text,paper.note,...paper.history??[]].forEach(line);
          actions(panel.buttons);
        }
        if (panel.close && panel.close !== "escape") actions([panel.close]);
        if (!panel.buttons?.includes("escape")) actions(["escape"]);
      } else {
        if (scene.searching || catalog.libraries.some(l => l.condition === "loading")) context.append(element("progress"));
        line(scene.hint);
        actions(scene.search_tools);
        for (const chip of scene.filters) context.append(...control(next,chip.button,undefined,chip.label));
        if (scene.clue) {
          line(scene.clue.title);
          line(scene.clue.detail);
          actions(scene.clue.buttons);
        }
        line(scene.count);
        if (choose) actions(scene.footer);
      }
      const references = scene.citation?.references ?? [];
      let index = 0;
      list.replaceChildren(...scene.sections.map(section => {
        const group = page.createDocumentFragment();
        if (section.word) {
          const word = button("subtle", section.word, () => {
            box.value = section.word;
            search();
            input.focus();
          });
          group.append(word, section.more ?? "");
        } else if (section.heading) {
          group.append(element("div","section-heading",section.title ?? words.picker[section.kind]));
        }
        for (const row of section.rows) {
          const at = index++;
          const node = element("fluent-option","choice");
          node.id = list.id + "-" + at;
          node.selected = scene.marked === at;
          const entry = references.find(ref => sameItem(ref.item,row.id));
          pickerRow(node,row,{added:entry?.added,note:entry?.note,highlighted:node.selected});
          node.addEventListener("mousedown",event => event.preventDefault());
          node.addEventListener("click",event => {
            event.stopPropagation();
            if (busy || event.detail > 1) return;
            if ((event.ctrlKey || event.metaKey) && place?.toggle) void click(place.toggle,spot,next);
            else void press({touch:"row",row:at},next);
          });
          if (choose && node.selected && next.main) {
            node.append(...control(next, next.main, undefined, chooseLabel));
          }
          const place = scene.row_menus.find(p => p.rows.includes(at));
          const spot = {at:"row", row:at};
          if (!choose && place?.inline.length) {
            const actions = element("span", "row-actions");
            actions.append(...place.inline.flatMap(id => control(next,id,spot)));
            node.append(actions);
          }
          if (place?.activate) node.ondblclick = event => {
            if (!(event.ctrlKey || event.metaKey) && !event.target.closest("fluent-button"))
              void click(place.activate,spot,next);
          };
          group.append(node);
        }
        return group;
      }));
      list.hidden = !!scene.panel || !index;
      input.setAttribute("aria-expanded", String(!list.hidden));
      input.removeAttribute("aria-activedescendant");
      if (scene.marked != null) input.setAttribute("aria-activedescendant",list.id+"-"+scene.marked);
      empty.hidden = !!scene.panel || !scene.empty;
      if (!empty.hidden) {
        const {title,detail,buttons} = scene.empty;
        empty.replaceChildren(element("span","empty-title",title));
        if (detail) empty.append(element("span","empty-detail",detail));
        empty.append(...buttons.flatMap(id => control(next,id)));
      }
      shown?.(scene,rows()[scene.marked], catalog);
      if (numbering) drawNumbers();

    }
    const viewport = list.closest(".scroller") ?? list;
    let numbering = false;
    function numbers() {
      const rect = viewport.getBoundingClientRect();
      return numberedRows(scene, session.typed(), {top:Math.max(0, rect.top), bottom:Math.min(innerHeight, rect.bottom)},
        [...list.querySelectorAll(".choice")]);
    }
    function drawNumbers() {
      for (const cap of list.querySelectorAll(".number-key")) cap.remove();
      if (numbering) for (const {node,chord} of numbers())
        node.append(element("kbd","number-key",chord.key));
    }
    function clearNumbers() {
      if (numbering) { numbering = false; drawNumbers(); }
    }
    viewport.addEventListener("scroll", () => { if (numbering) drawNumbers(); });
    input.addEventListener("keyup", event => { if (["Alt","Meta"].includes(event.key)) clearNumbers(); });
    input.addEventListener("blur", clearNumbers);
    session.watch({
      draw, write, written, query: () => input.value, close, failed:showError,
      opened: result => {
        catalog = result;
        if (scene?.opening === catalog.revision && !scene.searching && !catalog.libraries.some(l => l.condition === "loading"))
          context.querySelector("progress")?.remove();
      },
      assign: set => {
        if (composing() || pendingInput !== undefined) return;
        box.value = set.text;
        clear.hidden = !set.text;
        if (set.selected) input.select();
      },
      choose: works => {
        if (!list.isConnected) return false;
        const row=rows().find(r=>sameItem(r.id,works[0]?.item) && r.cite===works[0].cite);
        if (!row || !choose || works.length !== 1) return false;
        choose(row);
        return true;
      },
    });
    const search = () => {
      clear.hidden = !input.value;
      if (scene) void session.type(input.value).catch(showError);
      else pendingInput = input.value;
    };
    const composing = watchQuery(input, search);
    input.addEventListener("compositionstart", () => {if(scene) void press({touch:"composing"});});
    clear.onclick=()=>{box.value="";search();input.focus();};
    input.addEventListener("keydown", event => {
      if (busy || !scene || composing() || event.isComposing || event.keyCode===229) return;
      const plain = !event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey;
      if (!event.repeat && ["Alt","Meta"].includes(event.key)) {
        numbering = true;
        drawNumbers();
      }
      const spec = sceneKey(event, scene.buttons);
      if (event.key === "Enter" || spec) event.preventDefault();
      if (spec) {
        if (spec.id === "cite-row") {
          const target = numbers().find(({chord}) => chord.key === event.key);
          if (target && !event.repeat) void click(spec.id, {at:"row",row:target.row});
        } else if (spec.id === "focus-footer") {
          (choose ? context.querySelector("fluent-button:not([disabled])") : insert)?.focus();
        } else if (!(choose && spec.id === "add")) void click(spec.id);
      } else if (plain && !scene.panel) {
        const steps = {ArrowDown:1, ArrowUp:-1, PageDown:10, PageUp:-10}[event.key];
        if (steps || (event.key === "Backspace" && !input.value)) {
          event.preventDefault();
          if (steps || !event.repeat) void press(steps ? {touch:"move",steps} : {touch:"backspace"});
        }
      }
    });
    return {state:()=>scene, highlighted:()=>rows()[scene?.marked],click,press,control};
  }

  function report({ written, kept, listKept, stale, unresolved, outdated, damaged, warning, styleBack }) {
    // One is swapped, and the next one still stops the document.
    if (damaged !== undefined) {
      return tell(fill("refusalNamed", { message: words.refusals["unreadable-field"], citation: damaged }), "warning");
    }
    const settle = leftToSettle({ kept, listKept, stale, unresolved, outdated, warning }, {
      edited: words.kept, held: words.keptHeld, list: () => words.listEdited, library: () => words.libraryKept,
    });
    const parts = [words.writeResult(written), ...settle];
    const warn = settle.length > 0;
    // A citation that appears in the document needs no banner.
    if (written && !warn) return tell("");
    tell(parts.join(" "), warn ? "warning" : "info");
    for (const { id, correction, original } of kept) {
      if (!correction || !original) continue;
      const update = button("subtle", words.updateCitation, () => void perform(update,
        () => write("revise", { field: id, original, references: correction.correct.cites })));
      update.setAttribute("aria-label", `${words.updateCitation} ${original.text}`);
      corrections.set(update, original);
      get("status-text").append(" ", update);
    }
    if (styleBack) get("status-text").append(" ", styleBack);
  }

  // The same after a change of the whole document's look, which the person
  // asked for by name: what it left alone matters more than that it is done.
  function reportLook(result, done) {
    report(result);
    const { kept, unresolved, outdated, unprinted, warning } = result;
    if (warning || kept.length || unresolved || outdated) return;
    const message = [done, unprinted && !result.styleBack && words.unprinted, result.styleBack].filter(Boolean).join(" ");
    tell(message, unprinted ? "warning" : "info");
  }

  // Remove a preparatory quotation when the citation is refused before its write starts.
  async function writeDocument(command, values = {}, before, beginWrite = () => {}) {
    return withWord(async (doc) => {
      let taken = null;
      const typed = before ? await (doc.quote ?? doc.type)(before, () => { taken = beginWrite(); }) : null;
      let writing = false;
      try {
        return await run(command, { style: newStyle(), defaultStyle: true, ...values }, doc, steps, () => {
          beginWrite();
          writing = true;
        });
      } catch (error) {
        if (!writing && typed) {
          await typed.remove();
          // The document is as it was, so the reason counts, not a doubt.
          taken?.();
        }
        throw error;
      }
    });
  }

  // A write is done once Word has it, whatever happens to the list after it:
  // someone told that it failed does it again. Word can hold its next answer
  // until the pane is clicked again, so the list gets a moment to catch up
  // and otherwise finishes on its own rather than keep the pane busy.
  function relist() {
    return Promise.race([listCitations().catch(() => {}), new Promise((resolve) => setTimeout(resolve, 2000))]);
  }
  async function write(command, values = {}, before) {
    const result = await writeDocument(command, values, before);
    report(result);
    await relist();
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
      option.textContent = unlistedStyle(id);
    }
    // One check: the dropdown keeps an earlier option selected otherwise.
    for (const other of style.options) other.selected = other === option;
    // Fluent adds the menu's text field on its next update, which a start
    // on the Document tab can beat; the field then shows the selected option.
    if (style.control) style.control.value = option.text;
  }
  function readStyle(settings) {
    showStyle(documentStyle(settings));
    formatIn(shownStyle ?? newStyle());
  }
  style.addEventListener("change", () => {
    const chosen = newStyle();
    if (!shownStyle) formatIn(chosen);
    if (!shownStyle || chosen === shownStyle || busy) return;
    void perform(style, async () => {
      try {
        const result = await timed("restyle", () => withWord((doc) => {
          if (timings) {
            for (const phase of ["read", "places", "convert", "apply"]) {
              const work = doc[phase];
              if (work) doc[phase] = (...args) => timed(phase, () => work(...args));
            }
          }
          return run("refresh", { style: chosen, defaultStyle: false }, doc,
            (message) => timed("edit", () => steps(message)));
        }));
        shownStyle = chosen;
        formatIn(chosen);
        reportLook(result, (result.tracked ? words.restyledTracked : words.restyled)(style.control.value));
      } catch (error) {
        showStyle(shownStyle);
        throw error;
      }
      await timed("relist", relist);
    });
  });

  const insert = get("insert");
  const results = get("results");
  const query = searchBox(words.searchLibrary);
  query.id = "query";
  get("library-search").append(query);
  // A citation can hold several references, each with its own page, text
  // around it and author shown or omitted, as in Zotero's citation dialog.
  const addButton = get("add");
  const options = get("options");
  const form = get("citation-form");
  addButton.title = words.addTip("Shift");
  get("start-keys").replaceChildren(
    ...parts("startInsert", { key: element("kbd", null, "Enter") }), page.createElement("br"),
    ...parts("startAdd", { key: element("kbd", null, "Shift+Enter") }),
  );
  // The works this document already cites, one click from citing again, as in Zotero's citation dialog.
  function showCited(listed) {
    const counts = new Map();
    for (const item of listed.flatMap((citation) => citation.items)) {
      const { csl } = item;
      if (!csl?.title) continue;
      const authors = (csl.author ?? []).map(({ literal, given, family }) =>
        literal || [given, family].filter(Boolean).join(" ")).filter(Boolean);
      const work = { title: csl.title, authors, year: csl.issued?.["date-parts"]?.[0]?.[0] };
      const key = workKey(item);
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
  const citeLocator = locatorControl(null);
  get("locator").append(citeLocator.box);
  // Only Details owns a page edit. It names one occurrence, even for repeated papers.
  function chosenDetails() {
    const locator = citeLocator.read();
    return {locator, prefix:get("prefix").value, suffix:get("suffix").value, form:form.value || undefined};
  }
  // The engine's citation: what Return cites, and the references added to it.
  const preview = get("preview");
  const notes = get("picker-notes");
  let edited, styleOpening;
  function styledRuns(runs) {
    return runs.map(run => {
      const span = element(run.script === "superscript" ? "sup" : run.script === "subscript" ? "sub" : "span", null, run.text);
      if (run.italic) span.style.fontStyle = "italic";
      if (run.bold) span.style.fontWeight = "bold";
      if (run.underline) span.style.textDecoration = "underline";
      if (run.small_caps) span.style.fontVariant = "small-caps";
      return span;
    });
  }
  function showCitation(scene, highlighted, catalog) {
    const line = scene.citation;
    const refs = line?.references ?? [];
    const action = (id, on, label) => library.control(scene,id,on,label);
    const focus = page.activeElement?.dataset?.reference;
    const basket = get("basket-items");
    basket.replaceChildren(...refs.map((ref,reference) => {
      const item = element("li",ref.added ? "basket-item" : "typed-item");
      const spot = {at:"reference",reference};
      const label = [ref.label,ref.note,ref.problem].filter(Boolean).join(" · ");
      const [title] = action("focus-reference",spot,label);
      if (title) {
        title.className = "row-copy";
        title.title = label;
        title.dataset.reference = ref.id;
        if (ref.added) title.addEventListener("keydown", event => {
          if (!["ArrowUp","ArrowDown"].includes(event.key)) return;
          event.preventDefault();
          void library.press({touch:"reorder",reference,steps:event.key==="ArrowUp"?-1:1},scene);
        });
      }
      item.append(title ?? label, ...ref.menu.flatMap(group => group.buttons.flatMap(id => action(id,spot))));
      return item;
    }));
    if (focus) [...basket.querySelectorAll("[data-reference]")].find(n => n.dataset.reference === focus)?.focus();
    get("basket").hidden = !refs.length || !!scene.panel;
    preview.replaceChildren();
    if (line?.replaces) preview.append(line.replaces," ");
    const addPage = line?.add_page;
    const [link] = addPage && !scene.panel ? action(addPage.button,undefined,addPage.label) : [];
    if (link) {
      link.setAttribute("aria-label", addPage.description);
      preview.append(...styledRuns(addPage.before),link,...styledRuns(addPage.after));
    } else if (line?.display?.nodes.every(n => !n.blocks.length)) {
      preview.append(...line.display.nodes.flatMap(n => styledRuns(n.content)));
    } else if (line?.text) preview.append(line.text);
    preview.setAttribute("aria-busy", String(!!line?.writing));
    preview.hidden = !preview.textContent;
    notes.replaceChildren();
    for (const text of [line?.count,line?.left_out]) if (text) notes.append(element("div",null,text));
    if (!scene.panel) {
      if (scene.format_button) notes.append(...action(scene.format_button,undefined,scene.format));
      for (const id of scene.footer) if (id !== "add") notes.append(...action(id));
    }
    const panel = scene.panel;
    const ref = panel?.panel === "details" ? refs[panel.reference] : null;
    if (ref) {
      notes.append(element("strong",null,ref.label));
      if (edited !== ref.id) {
        get("prefix").value = ref.details.prefix ?? "";
        get("suffix").value = ref.details.suffix ?? "";
        citeLocator.label(ref.label);
        citeLocator.set(ref.details.locator ?? {term:ref.locator_kind,value:""}, panel.locators);
      }
      form.hidden = !panel.forms.length;
      form.setAttribute("aria-label", ref.label);
      form.replaceChildren(...panel.forms.map(value => {
        const example = panel.examples?.forms.find(f => f.form === value);
        const name = catalog.forms.find(f => f.form === value)?.name;
        const option = element("option",null,[name,example?.example].filter(Boolean).join(" · "));
        option.value = value;
        option.disabled = !!example?.reason;
        option.selected = value === ref.details.form;
        return option;
      }));
    }
    options.hidden = get("locator").hidden = !ref;
    if (ref && edited !== ref.id) citeLocator.value.focus();
    if (edited && !ref) {
      citeLocator.value.value = "";
      query.focus();
    }
    edited = ref?.id;
    notes.hidden = !notes.childElementCount;
    function footerButton(node, id, hidden) {
      const spec = scene.buttons.find(b => b.id === id);
      node.disabled = !spec || !!spec.off || !!panel;
      node.hidden = !!panel || hidden;
      node.querySelector("svg")?.remove();
      if (spec?.symbol) node.prepend(icon(spec.symbol, "start"));
      if (spec) node.querySelector("span").textContent = spec.short ?? spec.label;
    }
    footerButton(insert, scene.main, false);
    footerButton(addButton, "add", !scene.footer.includes("add"));
    offerPdf(panel ? undefined : highlighted);
    if (styleOpening!==scene.opening) {
      styleOpening=scene.opening;
      formatIn(shownStyle ?? newStyle());
    }
  }
  const opening = () => ({
    app: officeApp(office,host,platform), language:paneLanguage, summoned:true,
    presentation:{word_pane:true},
  });
  const cite=pickerSession(opening);
  const library=pickerView(cite,query,results,get("search-empty"),{
    shown:showCitation,
    close: async () => {
      if (!office.addin?.hide) return false;
      await office.addin.hide();
      return true;
    },
    async write({action,word,text,before},beginWrite) {
      if(action!=="send-to-editor") throw Error(words.unavailable);
      return word ? writeDocument("insert",citationValues(word),before,beginWrite)
        : withWord(async doc=>{await doc.type((before??"")+text,beginWrite);return {written:1,kept:[]};});
    },
    written(result) {
      report(result);
      return relist();
    },
  });
  function formatIn(id) {
    if(id && library.state()) void library.press({touch:"document-style",id});
  }
  get("insert-form").addEventListener("keydown", event => {
    const scene = library.state();
    if (scene?.panel?.panel !== "details" || event.target === form) return;
    const spec = sceneKey(event, scene.buttons);
    if (spec && spec.id !== "focus-footer" && spec.id !== "cite-row") { event.preventDefault(); void library.click(spec.id); }
  });
  for(const [field,control,event] of [[citeLocator.term,"locator-kind","change"],[citeLocator.value,"locator-value","input"],
    [get("prefix"),"prefix","input"],[get("suffix"),"suffix","input"],[form,"show-as","change"]]){
    field.addEventListener(event,()=>{
      const panel=library.state()?.panel;
      if(panel?.panel==="details") void library.press({touch:"details",reference:panel.reference,control,
        locator_kind:citeLocator.term.value||"page",details:chosenDetails()});
    });
  }
  addButton.addEventListener("click",()=>library.click("add"));
  const referenceList = get("reference-list");
  referenceList.addEventListener("click", () => void perform(referenceList, () => write("bibliography")));
  get("insert-form").addEventListener("submit", (event) => {
    event.preventDefault();
    if (!insert.disabled) void library.click(library.state()?.main);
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
  function offerPdf(row) {
    clearTimeout(pdfCheck);
    // The passages belong to one paper, so they close when the search moves to another.
    if (!sameItem(pdf?.item, row?.id) || pdf?.cite !== row?.cite) {
      pdf = null;
      pdfPanel.hidden = true;
    }
    findPdf.hidden = !pdf;
    if (!row || pdf) return;
    pdfCheck = setTimeout(async () => {
      try {
        const { attachments } = await rpc("attachments", { item: { by: "id", value: row.id } });
        const found = attachments.find((file) => file.media_type === "application/pdf" && file.text === "available");
        if (found && sameItem(library.highlighted()?.id, row.id) && library.highlighted()?.cite === row.cite) {
          pdf = { item: row.id, cite: row.cite, title: row.title, attachment: found.id };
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
    get("pdf-reference").textContent = pdf.title || words.untitled;
    pdfQuery.value = "";
    passages.replaceChildren();
    get("pdf-empty").hidden = true;
    pdfPanel.hidden = false;
    pdfQuery.control.focus({ preventScroll: true });
  });
  get("pdf-back").addEventListener("click", closePdf);
  pdfPanel.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !event.isComposing && event.keyCode !== 229) {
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
    const { item, cite: work, attachment } = pdf;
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
        const image = await rpc("page-image", { attachment, pdf_page: physical, width: 1600 }).catch(() => null);
        if (image?.png_base64) {
          const picture = element("img", "page-image");
          picture.src = `data:image/png;base64,${image.png_base64}`;
          picture.alt = words.pdfPage(physical);
          picture.title = words.zoomPage;
          picture.addEventListener("click", (event) => zoomPage(preview, picture, event, devicePixelRatio));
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
          const { pages } = await rpc("read", { attachment, first_page: physical, last_page: physical });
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
    for (const [label, quoting] of [[words.quote, true], [words.cite, false]]) {
      const review = button("subtle", label, () => {
        const current = library.highlighted();
        if (!sameItem(current?.id, item) || current?.cite !== work || pdf?.attachment !== attachment) {
          showError(new Error(words.passageMoved));
          return;
        }
        const excerpt = quoting ? shown.replace(/^…|…$/g, "") : quote;
        const drawn = library.state();
        closePdf();
        void perform(insert, async () => {
          const checked = await cite.act(drawn, {
            touch: "passage", cite: work, attachment, pdf_page: physical, words: excerpt, quoting,
          });
          if (checked.pane !== "passage" || checked.main !== "cite") {
            throw Error(checked.says[0]?.text ?? words.passageMoved);
          }
          await cite.act(checked, {touch:"button", id:"cite"});
        }, () => query.control);
      });
      review.disabled = !physical;
      review.setAttribute("size", "small");
      actions.append(review);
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
        if ((pdfQuery.value ?? "").trim() !== words_ || pdf?.attachment !== attachment) return;
        passages.replaceChildren(...answer.passages.map(passageRow));
        get("pdf-empty").textContent = words.pdfNothing;
        get("pdf-empty").hidden = Boolean(answer.passages.length);
      } catch (error) {
        showError(error);
      }
    }, searchDelay);
  });

  const citationList = get("citations");
  const swapping = pickerSession(() => ({...opening(),choose:"one"}));
  let closeEditor;
  let editorId = 0;

  // A search on a picker of its own, below `trigger` in `host`, one at a time. `choose` takes the reference.
  let closeSearch;
  function searchToggle(trigger, host, label, choose) {
    const id = `editor-search-${++editorId}`;
    let panel;
    const close = () => {
      panel.remove();
      trigger.setAttribute("aria-expanded", "false");
      closeSearch = undefined;
    };
    trigger.type = "button";
    trigger.setAttribute("size", "small");
    trigger.setAttribute("aria-expanded", "false");
    trigger.setAttribute("aria-controls", id);
    trigger.addEventListener("click", () => {
      if (closeSearch === close) return close();
      closeSearch?.();
      panel = element("div", "swap-picker");
      panel.id = id;
      const results = element("fluent-listbox", "rows");
      results.setAttribute("aria-label", words.references);
      results.id = `${id}-results`;
      results.hidden = true;
      const query = searchBox(label);
      const empty = element("p", "empty");
      empty.hidden = true;
      panel.append(query, results, empty);
      host.append(panel);
      pickerView(swapping, query, results, empty, {
        chooseLabel: trigger.textContent.trim(),
        close: () => { close(); trigger.focus(); return true; },
        choose: (row) => {
          close();
          trigger.focus({ preventScroll: true });
          choose(row);
        },
      });
      // Each search starts afresh.
      void swapping.open().catch(showError);
      trigger.setAttribute("aria-expanded", "true");
      closeSearch = close;
      query.focus();
    });
  }

  // One reference of a citation being edited: `from` is its place there, and `chosen` the work picked for it.
  function referenceEditor(original, from, chosen) {
    const node = element("div", "reference");
    const title = element("span", "row-title", chosen?.title || original?.title || (original?.missing ? words.missing : words.untitled));
    const was = {
      locator: original?.locator
        ? { term: original.label in words.terms ? original.label : "page", value: String(original.locator).trim() } : null,
      prefix: original?.prefix || null, suffix: original?.suffix || null, form: original?.suppressAuthor ? "year-only" : null,
    };
    const locator = locatorControl(was.locator);
    const swap = button("subtle", words.swap);
    swap.prepend(icon("link", "start"));
    const remove = button("subtle", null);
    remove.className = "remove";
    remove.type = "button";
    remove.setAttribute("icon-only", "");
    remove.setAttribute("size", "small");
    remove.append(icon("dismiss"));
    const name = () => {
      locator.label(title.textContent);
      remove.title = words.remove(title.textContent);
      remove.setAttribute("aria-label", remove.title);
    };
    searchToggle(swap, node, words.searchReplacement, (row) => {
      chosen = row;
      title.textContent = row.title || words.untitled;
      name();
    });

    const options = element("div", "options");
    options.id = `editor-options-${++editorId}`;
    const [prefix, suffix] = ["prefix", "suffix"].map((id) => {
      const input = element("fluent-text-input", id, words[id]);
      input.setAttribute("control-size", "small");
      input.setAttribute("autocomplete", "off");
      input.value = was[id] ?? "";
      return input;
    });
    const omit = element("fluent-checkbox");
    omit.id = `${options.id}-omit`;
    omit.checked = Boolean(was.form);
    const omitLabel = element("label", null, words.omitAuthor);
    omitLabel.htmlFor = omit.id;
    const omitRow = element("div", "checkbox-row");
    omitRow.append(omit, omitLabel);
    options.append(prefix, suffix, omitRow);
    const more = button("subtle", words.more, () => {
      options.hidden = !options.hidden;
      more.setAttribute("aria-expanded", String(!options.hidden));
    });
    more.type = "button";
    more.setAttribute("size", "small");
    more.setAttribute("aria-controls", options.id);
    options.hidden = !(was.prefix || was.suffix || was.form);
    more.setAttribute("aria-expanded", String(!options.hidden));
    name();
    const buttons = element("div", "reference-actions");
    buttons.append(swap, more, remove);
    node.append(title, buttons, locator.box, options);

    // Spaces another program left around the words are no change of the person's.
    const text = (input, before) => (input.value ?? "") === (before ?? "") ? before : (input.value ?? "").trim() || null;
    return {
      node, remove,
      // What the core is to write, or null for a lost reference without another in its place.
      read() {
        const now = {
          locator: locator.read(), prefix: text(prefix, was.prefix), suffix: text(suffix, was.suffix),
          form: omit.checked ? "year-only" : null,
        };
        if (!chosen) return from === undefined ? null : { kept: { index: from, was, now } };
        return { cite: { item: { by: "id", value: chosen.id }, locator: now.locator, prefix: now.prefix ?? "", suffix: now.suffix ?? "",
          suppress_author: Boolean(now.form) } };
      },
    };
  }

  function editCitation(citation, row, toggle) {
    const form = element("form", "editor");
    form.id = toggle.getAttribute("aria-controls");
    const list = element("div", "references");
    const adding = element("div", "add-reference");
    let references = [];
    // The last one stays: a citation without a reference says nothing.
    const show = () => { for (const { remove } of references) remove.hidden = references.length < 2; };
    function append(reference) {
      references.push(reference);
      list.append(reference.node);
      reference.remove.addEventListener("click", () => {
        closeSearch?.();
        references = references.filter((other) => other !== reference);
        reference.node.remove();
        show();
        add.focus({ preventScroll: true });
      });
      show();
    }
    const add = button("subtle", words.add);
    add.prepend(icon("add", "start"));
    adding.append(add);
    searchToggle(add, adding, words.searchLibrary, (found) => append(referenceEditor(null, undefined, found)));
    // Nothing is left in a damaged citation to hold on to: its one place is empty.
    citation.items.forEach((item, index) => append(referenceEditor(item, citation.damaged ? undefined : index)));
    form.append(list, adding);
    const actions = element("div", "editor-actions");
    let refused = false;
    const cancel = button(null, words.cancel, () => {
      closeEditor?.();
      toggle.focus({ preventScroll: true });
      // The document may have changed under the editor, as after Undo in Word.
      if (refused) void perform(toggle, () => listCitations(), () => get(toggle.id) ?? get("document-more"));
    });
    const save = element("fluent-button", null, words.updateCitation);
    save.setAttribute("appearance", "primary");
    save.type = "submit";
    actions.append(cancel, save);
    form.append(actions);
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      // Return in a replacement search belongs to that picker. Fluent also
      // submits its enclosing form before the chosen work arrives.
      if (busy || closeSearch && !event.submitter) return;
      const revised = references.map(({ read }) => read());
      if (revised.includes(null)) return showError(Error(words.refusals["unreadable-field"]));
      if (revised.length === citation.items.length && revised.every(({ kept }) => kept && JSON.stringify(kept.now) === JSON.stringify(kept.was))) {
        closeEditor?.();
        toggle.focus({ preventScroll: true });
        return;
      }
      void perform(save, () => write("revise", { field: citation.id, original: citation, references: revised })
        .catch((error) => { refused = true; throw error; }),
        () => get(toggle.id) ?? get("document-more"));
    });
    row.append(form);
    row.dataset.open = "";
    toggle.setAttribute("aria-expanded", "true");
    toggle.querySelector("use").setAttribute("href", "#icon-chevron-down");
    closeEditor = () => {
      closeSearch?.();
      form.remove();
      delete row.dataset.open;
      toggle.setAttribute("aria-expanded", "false");
      toggle.querySelector("use").setAttribute("href", "#icon-chevron-right");
      closeEditor = undefined;
    };
  }

  function statusNote(text, tone = "warning") {
    const note = element("span", "status-note");
    note.dataset.tone = tone;
    note.append(icon(tone), element("span", null, text));
    return note;
  }

  // The document's bibliography, once it has one: the main button goes there.
  let bibliographyField = null;
  const bibliographyButton = get("bibliography");
  function showBibliography(id, cited) {
    bibliographyField = id;
    get("edit-bibliography").hidden = !id;
    bibliographyButton.textContent = id ? words.goToBibliography : words.bibliography;
    // Nothing to list yet: the button waits, quietly, for the first citation.
    const waiting = !id && !cited;
    bibliographyButton.disabled = waiting;
    if (waiting) bibliographyButton.removeAttribute("appearance");
    else bibliographyButton.setAttribute("appearance", "primary");
  }

  let listingRevision = 0;
  async function listCitations(atCaret = false) {
    const revision = ++listingRevision;
    const surveyed = await withWord(survey);
    const { caret, citations: listed, bibliography: shownBibliography, others } = surveyed;
    if (revision !== listingRevision) return;
    for (const [update, original] of corrections) {
      if (!listed.some(({ id, code, text, held }) => id === original.id && code === original.code && text === original.text
        && Boolean(held) === Boolean(original.held))) {
        update.remove();
        corrections.delete(update);
      }
    }
    const lost = await citationsLost(surveyed, fields).catch(() => false);
    const settings = await reviewCitations("word", surveyed, rpc);
    if (revision !== listingRevision) return;
    showBibliography(shownBibliography, listed.length);
    // Another manager's citations stay as they are: only that app can update them.
    const otherNotes = Object.entries(others ?? {}).map(([app, count]) => fill("otherCitations", { app, count }));
    get("other-citations").hidden = !otherNotes.length;
    get("other-citations").replaceChildren(...otherNotes.map((line) => statusNote(line)));
    get("citation-count").textContent = listed.length ? new Intl.NumberFormat(paneLanguage).format(listed.length) : "";
    const cautionList = get("list-edited");
    cautionList.hidden = !settings.list?.issues.length;
    if (!cautionList.hidden) {
      const held = settings.list.issues.includes("held");
      const restore = button("subtle", words.restore, () => void perform(restore,
        () => write("restore", { field: surveyed.list.id, original: surveyed.list }), () => bibliographyButton));
      restore.setAttribute("size", "small");
      cautionList.replaceChildren(statusNote(held ? words.held : words.listEdited), ...(held ? [] : [restore]));
    }
    // Long documents read best under their own headings.
    const { headings, under } = surveyed.sections ?? { headings: [] };
    showCited(listed);
    readStyle(settings);
    showLanguage(documentLanguage(settings) ?? "");
    readDocumentOptions(settings);
    await settled();
    if (revision !== listingRevision || (atCaret && closeEditor)) return;
    unlinkArea.hidden = !listed.length;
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
      const { issues, actions } = settings.fields[index];
      if (issues.length) {
        const caution = element("div", "caution");
        const note = statusNote(issues.map(id => words[id]).join(" · "));
        caution.append(note);
        for (const command of actions) {
          const choice = button("subtle", words[command], () => void perform(choice,
            () => write(command, { field: citation.id, original: citation }), () => get(toggle.id) ?? get("document-more")));
          choice.setAttribute("size", "small");
          caution.append(choice);
        }
        row.append(caution);
      }
      if (atCaret && citation.id === caret && citation.items.length) editCitation(citation, row, toggle);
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
    get("document-empty").textContent = lost ? words.citationsLost : words.noCitations;
    get("document-empty").hidden = Boolean(rows.length);
    if (atCaret) citationList.querySelector("[data-open]")?.scrollIntoView({ block: "nearest" });
  }

  function confirmChange(id) {
    const dialog = get(`${id}-dialog`);
    const confirm = get(`${id}-confirm`);
    const cancel = get(`${id}-cancel`);
    return new Promise((resolve) => {
      const answer = (value) => () => {
        confirm.onclick = cancel.onclick = dialog.onclose = null;
        dialog.hide();
        resolve(value);
      };
      confirm.onclick = answer(true);
      cancel.onclick = dialog.onclose = answer(false);
      dialog.show();
    });
  }

  // Zotero keeps the citation language with the style in the document.
  const language = get("language");
  let shownLanguage = "";
  function showLanguage(locale) {
    shownLanguage = locale;
    for (const option of language.options) option.selected = option.value === shownLanguage;
  }
  language.addEventListener("change", () => {
    const locale = language.value ?? "";
    if (locale === shownLanguage || busy) return;
    void perform(language, async () => {
      try {
        report(await withWord((doc) => run("language", { style: newStyle(), defaultStyle: true, locale: locale || null }, doc, steps)));
        shownLanguage = locale;
      } catch (error) {
        showLanguage(shownLanguage);
        throw error;
      }
      await relist();
    });
  });

  const optionControls = page.querySelectorAll("[data-document-option]");
  let shownOptions = {};
  function readDocumentOptions(settings) {
    shownOptions = documentOptions(settings);
    for (const checkbox of optionControls) checkbox.checked = shownOptions[checkbox.dataset.documentOption];
  }
  for (const checkbox of optionControls) {
    const option = checkbox.dataset.documentOption;
    checkbox.addEventListener("change", () => {
      const checked = checkbox.checked;
      const saved = shownOptions[option] ?? false;
      if (checked === saved) return;
      if (busy) {
        checkbox.checked = saved;
        return;
      }
      void perform(checkbox, async () => {
        try {
          const result = await withWord((doc) => run("document-options", { style: newStyle(), defaultStyle: true, [option]: checked }, doc, steps));
          shownOptions = { ...shownOptions, [option]: checked };
          await relist();
          report(result);
        } finally {
          checkbox.checked = shownOptions[option] ?? saved;
        }
      });
    });
  }

  const unlinkButton = get("unlink");
  const unlinkArea = get("unlink-area");
  const unlinkDialog = get("unlink-dialog");
  unlinkButton.addEventListener("click", () => {
    // Nobody can review it afterwards, so the person hears that first.
    void withWord((doc) => doc.tracking?.()).catch(() => false).then((tracked) => {
      get("unlink-tracked").hidden = !tracked;
      unlinkDialog.show();
    });
  });
  get("unlink-cancel").addEventListener("click", () => unlinkDialog.hide());
  get("unlink-confirm").addEventListener("click", () => {
    unlinkDialog.hide();
    void perform(unlinkButton, async () => {
      await withWord(doc => unlink(doc, steps));
      await relist();
      tell(words.unlinked);
    }, () => get("bibliography"));
  });

  const moreActions = get("document-more");
  for (const [name, label, format] of words.exportFormats) {
    const choice = element("fluent-menu-item", null, label);
    get("export-menu").append(choice);
    choice.addEventListener("click", () => {
      let count = 0;
      const text = withWord(citations).then(async (listed) => {
        const records = citedRecords(listed);
        count = records.length;
        if (!count) throw new Error(words.nothingCited);
        const answer = await rpc("records", { records, output: { kind: "preset", name } });
        return answer.text;
      });
      void perform(moreActions, async () => {
        await copyText(text, words.notCopied);
        tell(words.copied(format, count), "info");
      });
    });
  }

  get("edit-bibliography").addEventListener("click", () => void perform(moreActions, async () => {
    const review = await writeDocument("review-bibliography");
    // Words changed in the text would be lost with the first entry changed here.
    if (review.listKept) return tell(words.listEdited, "warning");
    if (!review.entries.length) return tell(words.noUpdates);
    const editor = get("entry-editor");
    bibliographyEditor(editor, review, words, values => void perform(moreActions, async () => {
      await write("edit-bibliography", values);
      editor.replaceChildren();
    }));
  }));
  get("undo-change").addEventListener("click", () => void perform(moreActions, () => write("undo"), () => moreActions));
  get("refresh-library").addEventListener("click", () => void perform(moreActions, () => write("refresh", { currentLibrary: true }), () => moreActions));
  get("refresh").addEventListener("click", () => void perform(moreActions,
    () => write("refresh", { confirmZotero: () => confirmChange("zotero") }), () => moreActions));
  bibliographyButton.addEventListener("click", () => void perform(bibliographyButton, async () => {
    if (bibliographyField && await withWord((doc) => doc.reveal(bibliographyField))) return;
    await write("bibliography");
  }));

  // The list follows the document: after a quiet moment once the selection
  // moves or a paragraph changes, as when the picker gives the document another
  // style, while the Document tab shows and Ibis is not writing.
  let following = null;
  function follow() {
    clearTimeout(following);
    following = setTimeout(() => {
      // Not under someone working in the pane, such as editing a citation.
      if (busy || closeEditor || page.hasFocus() || activeTab?.id !== "tab-document" || page.hidden) return;
      void listCitations(true).catch(() => {});
    }, 2000);
  }
  office.context.document?.addHandlerAsync?.(office.EventType.DocumentSelectionChanged, follow);
  page.addEventListener("visibilitychange", follow);
  if (!textOnly && office.context.requirements.isSetSupported("WordApi", "1.6")) {
    void word.run(async (context) => {
      context.document.onParagraphChanged.add(async () => follow());
      await context.sync();
    }).catch(() => {});
  }

  const clueList = get("clue-results");
  const citeAll = get("cite-all");
  let found;
  let choices = [];

  function selectedClues() {
    return choices.filter(({ include }) => include.checked && !include.disabled);
  }

  let typedPreview = 0;
  const pickedWorks = (picked) => picked.map((choice) => ({ ...chosen(choice, choice.picks), says: choice.says }));

  function showChanges(count) {
    found.count = count;
    get("typed-changes").textContent = words.typedChanges(count);
    citeAll.disabled = false;
  }

  function countClues(event) {
    const ticket = ++typedPreview;
    get("typed-changes").textContent = "";
    const count = selectedClues().length;
    const total = (found?.typed ?? found?.matches)?.length ?? 0;
    get("clue-count").textContent = total ? words.ready(count, total) : "";
    citeAll.replaceChildren(found?.typed ? words.typedRepair(count) : words.citeAll);
    citeAll.disabled = !count;
    if (!found?.typed || !count) return;
    if (!event) return showChanges(found.count);
    // The selection changes disambiguation and the live list. Never enable
    // Repair on a reply for an earlier set of ticks.
    citeAll.disabled = true;
    const picked = selectedClues();
    const { scan } = found;
    void withWord((doc) => typedWords(doc, scan, pickedWorks(picked), fields, newStyle())).then(({ words: preview, formatted, count }) => {
      if (ticket !== typedPreview) return;
      if (formatted.size) return tell(words.typedFormatted, "warning");
      for (const choice of picked) choice.show(preview.get(choice.index));
      showChanges(count);
    }).catch((error) => { if (ticket === typedPreview) showError(error); });
  }

  // The typed citations the document's own list settles, then those to look at.
  function typedRows() {
    const group = (title, list) => list.length ? [element("li", "section-title", title), ...list.map((citation) => {
      const { index, text, cite, place, sure, says = cite } = citation;
      const { picks, doubts } = typedReview(citation);
      return clueRow(index, text, citation, {
        cite, says, picks, label: words.typedInclude(text), checked: sure, disabled: place !== "text",
        notes: place === "text"
          ? doubts.map((doubt) => words.typedDoubts[doubt])
          : [{ formatted: words.typedFormatted, revised: words.typedRevised,
              annotated: words.typedAnnotated, locked: words.typedLocked }[place] ?? words.typedLost],
      });
    })] : [];
    return [
      ...group(words.typedSure, found.typed.filter(({ sure }) => sure)),
      ...group(words.typedLook, found.typed.filter(({ sure }) => !sure)),
    ];
  }

  function renderClues() {
    choices = [];
    clueList.replaceChildren(...(found?.typed ? typedRows() : (found?.matches ?? []).map((match, index) => {
      const clue = found.scan.clues[index].text;
      return clueRow(index, clue, match, {
        label: words.include(clue), checked: match.references?.every(({ decided }) => decided),
      });
    })));
    countClues();
  }

  function clueRow(index, clue, match, { label, checked, disabled = false, notes = [], cite, says, picks = match.references?.map(() => 0) }) {
    const row = element("li", "clue");
    const meta = element("span", "row-meta", clue);
    meta.title = clue;
    row.append(meta);
    if (match.outcome === "invalid") {
      row.append(statusNote(words.invalidClue[match.error]));
      return row;
    }

    const include = element("fluent-checkbox");
    include.setAttribute("aria-label", label);
    // The checkbox forgets a property set before it is in the page.
    const off = disabled || !match.references.every(({ candidates }) => candidates.length);
    include.toggleAttribute("disabled", off);
    include.checked = !off && checked;
    include.addEventListener("change", countClues);
    // Only an explicit Repair can authorize changes to the document.
    // Only a second press on Repair can accept new wording for this selection.
    const other = element("p", "clue-says");
    const choice = { index, include, picks, references: match.references, show(text, reviewed = false) {
      choice.says = reviewed ? text : cite;
      other.hidden = text === cite;
      other.textContent = other.hidden ? "" : words.typedSays(text);
    } };
    choice.show(says);
    choices.push(choice);

    const summary = element("label");
    summary.htmlFor = include.id = `include-${index}`;
    function showPicks() {
      if (match.distinct) {
        const ids = match.references.map(({ candidates }, i) => JSON.stringify(candidates[picks[i]]?.item));
        const blocked = off || picks.includes(-1) || new Set(ids).size !== ids.length;
        include.toggleAttribute("disabled", blocked);
        if (blocked) include.checked = false;
      }
      summary.replaceChildren(...match.references.map(({ locator, candidates, suppress_author }, at) => {
        const reference = element("span", "clue-reference");
        const work = candidates[picks[at]];
        if (suppress_author && work) {
          const copy = element("span", "row-copy");
          recordRow(copy, work);
          reference.append(copy);
        } else {
          reference.append(element("span", "row-title clue-title", work ? work.title || words.untitled : words.noMatch));
        }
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
    match.references.forEach(({ query, text, candidates }, at) => {
      if (candidates.length < 2) return;
      if (match.references.length > 1) alternatives.append(element("p", "row-meta", query ?? text));
      const list = element("div", "alternative-list");
      const buttons = candidates.slice(0, 5).map((candidate, nth) => {
        const pick = button("subtle", null, () => {
          const wasChecked = include.checked;
          buttons[picks[at]]?.setAttribute("aria-pressed", "false");
          picks[at] = nth;
          pick.setAttribute("aria-pressed", "true");
          showPicks();
          choice.show(cite);
          if (wasChecked && found?.typed) countClues(true);
        });
        pick.setAttribute("aria-pressed", String(nth === picks[at]));
        pick.className = "list-button";
        const copy = element("span", "row-copy");
        recordRow(copy, candidate);
        if (candidate.detail) copy.append(element("span", "row-meta clue-detail", candidate.detail));
        pick.append(copy);
        return pick;
      });
      list.append(...buttons);
      alternatives.append(list);
    });
    row.append(...notes.map((note) => statusNote(note)), other);
    return row;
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
  const findTypedButton = get("find-typed");
  const scanTyped = () => withWord((doc) => findTyped(doc, (params) => rpc("typed-citations", params), fields, newStyle()));
  findTypedButton.addEventListener("click", () => void perform(findTypedButton, async () => {
    found = undefined;
    renderClues();
    found = await scanTyped();
    renderClues();
    if (!found.typed.length) tell(words.typedNone);
  }));
  async function repair() {
    const picked = selectedClues();
    if (!picked.length) return;
    const { other, repaired, count, left = [], partial } = await withWord((doc) => repairTyped(doc, found.scan,
      pickedWorks(picked), fields, newStyle(), found.count));
    const kept = left.map(({ index, changed }) => {
      const choice = picked.find((row) => row.index === index);
      choice.include.checked = false;
      choice.include.disabled = true;
      return fill(changed ? "typedChangedRecord" : "typedProtected", { text: found.scan.citations[index].text });
    });
    if (other) {
      for (const choice of picked) if (other.has(choice.index)) choice.show(other.get(choice.index), true);
      if (count !== undefined) showChanges(count);
      tell([count !== undefined ? words.typedRecheck : words.typedOther(other.size), ...kept].join(" "));
      return;
    }
    found = undefined;
    renderClues();
    if (partial) return tell(words.typedPartial, "warning");
    const message = [repaired && words.typedRepaired(repaired), ...kept].filter(Boolean).join(" ");
    const report = await afterRepair(message, async () => {
      await relist();
      found = await scanTyped();
      renderClues();
    }, words.typedRescan);
    tell(report, left.length || report !== message ? "warning" : "info");
  }
  citeAll.addEventListener("click", () => void perform(citeAll, async () => {
    if (found?.typed) return repair();
    const selected = selectedClues().map(({ index, picks, references }) => ({
      index,
      references: references.map(({ candidates, locator, prefix }, at) => ({
        item: { by: "id", value: candidates[picks[at]].item },
        locator,
        ...(prefix ? { prefix } : {}),
      })),
    }));
    if (!selected.length) return;
    await withWord((doc) => citeClues(doc, found.scan, selected, fields, newStyle()));
    found = undefined;
    renderClues();
    await relist();
    tell(words.cluesCited(selected.length), "info");
  }, () => find));

  function open(tab) {
    if (busy || !tab || tab === activeTab) return;
    activeTab = tab;
    rememberView(page, tab.id);
    // A note on what just happened belongs to the tab it happened on; a warning stays.
    if (status.getAttribute("intent") === "info") tell("");
    if (tab.id === "tab-document") void perform(moreActions, () => listCitations(true), () => tab);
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
  void cite.open().catch(showError);
  welcome.hidden = true;
  controls.hidden = false;
  const saved = get(readView(page));
  if (saved?.parentElement === tablist && !saved.hidden) tablist.activeid = saved.id;
  if (tablist.activetab) open(tablist.activetab);
  // The press that found Ibis restarted reloaded the pane instead of acting.
  // Opening the tab clears the last message, so this one comes after.
  try {
    if (sessionStorage.getItem(reconnected)) {
      sessionStorage.removeItem(reconnected);
      tell(words.reconnected, "warning");
    }
  } catch {
    // No storage, no note.
  }
}

function start(page) {
  page.documentElement.lang = paneLanguage;
  page.documentElement.dir = direction;
  for (const node of page.querySelectorAll("[data-word], [data-label], [data-tip]")) {
    if (node.dataset.word) node.textContent = words[node.dataset.word];
    if (node.dataset.label) node.setAttribute("aria-label", words[node.dataset.label]);
    if (node.dataset.tip) node.title = words[node.dataset.tip];
  }
  const example = page.createElement("code");
  example.className = "clue-token";
  example.textContent = CLUE_EXAMPLE;
  page.getElementById("clue-help").append(...parts("clueHelp", { example }));
  page.getElementById("welcome").textContent = words.waiting;
}

if (globalThis.document) {
  start(document);
  await import("./vendor/web-components.min.js");
  globalThis.Office?.onReady(({ host, platform }) => mountPane(document, Office, globalThis.Word, host, platform));
}
