// Trusted adapter shared by QuickJS and the Node differential oracle.
(() => {
  "use strict";
  CSL.debug = () => {};
  CSL.error = (message) => {
    // The pinned processor catches native errors while building trusted style
    // attributes (and previews). Preserve only those exact forwarding shapes.
    const cause = typeof message === "string" && /^(?:@[a-z-]+ attribute: |Error running CSL processor for preview: )(RangeError: Maximum call stack size exceeded|InternalError: out of memory(?: in regexp execution)?)$/.exec(message)?.[1];
    if (cause === "RangeError: Maximum call stack size exceeded") throw RangeError("Maximum call stack size exceeded");
    if (cause) {
      const error = Error("out of memory");
      error.name = "InternalError";
      throw error;
    }
    throw Error("citation formatting failed");
  };
  const engines = new Map();
  let activeItems = new Map();
  const processNumber = CSL.Engine.prototype.processNumber;
  CSL.Engine.prototype.processNumber = function (node, item, variable) {
    // Keep the printed hyphen in a public law number.
    if (variable === "number" && item?.type === "legislation" && /^[0-9]+-[0-9]+$/.test(item.number)) {
      item = { ...item, number: item.number.replace("-", "\\-") };
    }
    return processNumber.call(this, node, item, variable);
  };
  const dateAsSortKey = CSL.dateAsSortKey;
  CSL.dateAsSortKey = function (state, item, isMacro) {
    const variable = this.variables[0];
    const sort = activeItems.get(String(item.id))?.["ibis-date-sort"]?.[variable];
    if (!sort) return dateAsSortKey.call(this, state, item, isMacro);
    // Only the sort call sees a numeric year. The registered date remains a
    // literal, so rendering never duplicates its year or drops its letters.
    const date = { ...item[variable], year: sort.year };
    delete date.raw;
    delete date["date-parts"];
    dateAsSortKey.call(this, state, { ...item, [variable]: date }, isMacro);
    // Source letters follow the processor's a..z, aa.. sequence. Length-first
    // ordering avoids both lexicographic aa-before-b and numeric overflow.
    // Numeric collation ignores punctuation: an alphabetic boundary prevents
    // the length digits from enlarging the processor's numeric date key.
    const suffix = sort.suffix ? "s" + String(sort.suffix.length).padStart(8, "0") + sort.suffix : "";
    state.output.append(suffix, isMacro && state.tmp.extension ? "macro-with-date" : "empty");
  };
  // Core supplies checked, decoded text runs separately from literal markup.
  const markup = /(<\/?(?:i|b|sc|sub|sup)>|<span\s+class="no(?:case|decor)"[^>]*>|<span\s+style="font-variant:\s*small-caps;?"[^>]*>|<\/span>)/g;
  // Periods cannot distinguish a subtitle from an abbreviation ("vs. y").
  // Keep the processor's explicit subtitle delimiters and capitalization,
  // but never split a protected span or a markup attribute into case fragments.
  const subtitleStops = ["!\\s+", "\\?\\s+", "\\s*:+\\s+", "\\s*—\\s*", "\\s+-\\s+", "\\s*---*\\s*"];
  const subtitlePattern = {
    match: new RegExp("(" + subtitleStops.join("|") + ")", "g"),
    matchfirst: new RegExp("^(" + subtitleStops.join("|") + ")"),
    split: new RegExp("(?:" + subtitleStops.join("|") + ")"),
  };
  const splitSubtitle = (text) => {
    if (!text) return text;
    const parts = [], spans = [];
    let cursor = 0, start = 0, protectedDepth = 0;
    const stopsThrough = (end) => {
      if (protectedDepth) return;
      for (const stop of text.slice(cursor, end).matchAll(subtitlePattern.match)) {
        const offset = cursor + stop.index;
        parts.push(text.slice(start, offset).trim(), stop[0]);
        start = offset + stop[0].length;
      }
    };
    for (const tag of text.matchAll(markup)) {
      stopsThrough(tag.index);
      if (tag[0] === "</span>") {
        if (spans.pop()) protectedDepth--;
      } else if (tag[0].startsWith("<span")) {
        const protectedSpan = /^<span\s+class="nocase"/.test(tag[0]);
        spans.push(protectedSpan);
        if (protectedSpan) protectedDepth++;
      }
      cursor = tag.index + tag[0].length;
    }
    stopsThrough(text.length);
    parts.push(text.slice(start));
    return parts;
  };
  const withSubtitleBoundaries = (state, render, receiver, args) => {
    if (!state.opt.development_extensions.uppercase_subtitles) return render.apply(receiver, args);
    const pattern = CSL.TITLE_SPLIT_REGEXP, split = CSL.TITLE_SPLIT;
    CSL.TITLE_SPLIT_REGEXP = subtitlePattern;
    CSL.TITLE_SPLIT = splitSubtitle;
    try { return render.apply(receiver, args); }
    finally { CSL.TITLE_SPLIT_REGEXP = pattern; CSL.TITLE_SPLIT = split; }
  };
  const extractTitle = CSL.extractTitleAndSubtitle, caseTitle = CSL.titlecaseSentenceOrNormal;
  CSL.extractTitleAndSubtitle = function (...args) { return withSubtitleBoundaries(this, extractTitle, this, args); };
  CSL.titlecaseSentenceOrNormal = function (...args) { return withSubtitleBoundaries(args[0], caseTitle, this, args); };
  // The processor's text format opens a block with a line break but never
  // closes it, gluing the next word to the block's last one: "Noor2021". HTML
  // shows the break, so the text keeps it too, and one-line folding spaces it.
  CSL.Output.Formats.text["@display/block"] = (state, str) => "\n" + str + "\n";
  CSL.Output.Formats.text["@display/indent"] = (state, str) => "\n    " + str + "\n";
  // The processor writes the end of a date range, such as the 2026 of
  // "2020–2026", through a second queue. The level open there is the one the
  // last range left or, before the first range, the last date the style
  // built. So a range took affixes, a delimiter or bold from another date:
  // "(2020–(2026))", "2021–**2024**". Each date opens its own, with its
  // delimiter only: its own level already formats the whole range.
  const buildDate = CSL.Node.date.build;
  CSL.Node.date.build = function (state, target) {
    if (this.tokentype === CSL.START || this.tokentype === CSL.SINGLETON) {
      const range = CSL.Util.cloneToken(this);
      range.strings.prefix = range.strings.suffix = "";
      range.decorations = [];
      this.execs.unshift((state) => {
        state.tmp.date_token = range;
        state.dateput.string(state, state.dateput.queue);
        state.dateput.openLevel(range);
      });
    }
    return buildDate.call(this, state, target);
  };
  let literalLessThan = null;
  const checkedText = (text) => literalLessThan && text ? text.split(literalLessThan).join("<") : text;
  // A DOI is encoded for a URL exactly once, as the record is read
  // (`doiForUrl` below): the processor encodes one DOI up to three times on
  // its way to a link, so its own encoding does nothing.
  CSL.Util.encodeDoiForUrl = (doi) => doi;
  // The processor links every URL and DOI by prefixing doi.org to anything
  // without a lower-case scheme, and builds the link from the escaped text.
  // Here a web address or a DOI links, with the address taken back from the
  // text; text that cannot be one address, such as one with a space or a
  // tag in it, stays unlinked.
  const link = (state, text) => {
    const shown = text.replace(/&#(38|60|62);/g, (_, code) => String.fromCharCode(Number(code)));
    const target = /^https?:\/\//i.test(shown) ? shown : /^10\./.test(shown) ? `https://doi.org/${shown}` : null;
    if (!target || /[\s"<>\\]/.test(target)) return text;
    return `<a href="${target.replace(/&/g, "&#38;")}">${text}</a>`;
  };
  CSL.Output.Formats.html["@DOI/true"] = link;
  CSL.Output.Formats.html["@URL/true"] = link;
  // The steps below run for every piece of text and every element of a style,
  // hundreds of thousands of times for one thesis. Each does what the
  // processor's own does, without its work where nothing can change.
  const escaped = new RegExp(`[&<>]|\\s\\s|${CSL.SUPERSCRIPTS_REGEXP.source}`);
  for (const format of ["text", "html", "rtf"]) {
    const escape = CSL.Output.Formats[format].text_escape;
    CSL.Output.Formats[format].text_escape = (text) => {
      const checked = checkedText(text);
      return checked && format === "html" && !escaped.test(checked) ? checked : escape(checked);
    };
  }
  const FlipFlopper = CSL.Util.FlipFlopper;
  CSL.Util.FlipFlopper = function (state) {
    FlipFlopper.call(this, state);
    const processTags = this.processTags;
    const marks = ["<", '"', "'", "\u2019", ...["open-quote", "close-quote", "open-inner-quote", "close-inner-quote"].map((term) => state.getTerm(term)).filter(Boolean)];
    this.processTags = (blob) => {
      if (marks.some((mark) => blob.blobs.includes(mark))) processTags(blob);
    };
  };
  CSL.Stack.prototype.value = function () { return this.mystack[this.mystack.length - 1]; };
  CSL.tokenExec = function (token, Item, item) {
    let next = token.next;
    if (token.test) {
      const met = token.test(Item, item) ? "succeed" : "fail";
      this.tmp.jump.replace(met);
      next = token[met];
    }
    const { execs } = token;
    for (let i = 0, length = execs.length; i < length; i++) next = execs[i].call(token, this, Item, item) || next;
    return next;
  };
  // A record's DOI, bare and encoded once for a URL. A doi.org address is
  // read back to its DOI first; another address is left as it is.
  const doiForUrl = (doi) => {
    const resolver = /^https?:\/\/(dx\.)?doi\.org\//i.exec(doi);
    if (!resolver && /^https?:\/\//i.test(doi)) return doi;
    let bare = resolver ? doi.slice(resolver[0].length) : doi;
    if (resolver) try { bare = decodeURIComponent(bare); } catch { /* kept as written */ }
    return bare.replace(/[\u0000- "#%<>?[\\\]^`{|}\u007F-\u009F]/g, encodeURIComponent);
  };
  const processorItems = (request) => {
    // One unused symbol protects literal less-than signs in every text scalar.
    const used = new Set(JSON.stringify(request));
    literalLessThan = null;
    for (const [start, end] of [[0xe100, 0xf8ff], [0xf0000, 0xffffd], [0x100000, 0x10fffd]]) {
      for (let code = start; code <= end; code++) {
        const candidate = String.fromCodePoint(code);
        if (!used.has(candidate)) { literalLessThan = candidate; break; }
      }
      if (literalLessThan) break;
    }
    if (!literalLessThan) return null;
    const literal = (value) => {
      if (typeof value === "string") return value.replace(/</g, () => literalLessThan);
      if (Array.isArray(value)) return value.map(literal);
      if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([key, child]) => [key, literal(child)]));
      return value;
    };
    return request.items.map(({ ["ibis-rich-text"]: rich = {}, ...item }) => ({
      ...literal(typeof item.DOI === "string" ? { ...item, DOI: doiForUrl(item.DOI) } : item),
      ...Object.fromEntries(Object.entries(rich).map(([field, parts]) => [field,
        parts.map((part) => part.text === undefined ? part.markup : literal(part.text)).join("")
      ])),
    }));
  };
  // One request's records as the processor reads them, until they are closed.
  // The conformance run reads the suite's records through this same path.
  const items = Object.freeze({
    open: (request) => {
      const converted = processorItems(request);
      if (converted) activeItems = new Map(converted.map((item) => [item.id, item]));
      return converted;
    },
    close: () => {
      activeItems.clear();
      literalLessThan = null;
    },
  });
  globalThis.__ibisItems = items;
  const remember = globalThis.__ibisRemember;
  // Observe each final cite's newly emitted tree without enabling wrappers,
  // rendering it again or changing blobs. Ownership follows those exact roots
  // through the processor's normal serialization, including sorting/collapse.
  const unverified = Object.freeze({});
  let observation = null;
  // While a document is written, what each of its citations with a locator prints.
  let owners = null;
  // Called after each citation and entry of a document is written, and with
  // nothing written each time the processor looks at how a reference reads:
  // telling a long document's references apart takes a while.
  let step = null;
  const process_CitationCluster = CSL.Engine.prototype.process_CitationCluster;
  CSL.Engine.prototype.process_CitationCluster = function (...args) {
    const result = process_CitationCluster.apply(this, args);
    step?.(1);
    return result;
  };
  const { getAmbiguousCite } = CSL;
  CSL.getAmbiguousCite = function (...args) {
    step?.(0);
    return getAmbiguousCite.apply(this, args);
  };
  const observed = (engine, format, area, indices, own) => ({ engine, format, area, own, seen: new Map(), roots: new WeakMap(), parts: [], indices, occurrences: new Map() });
  // An affix alone does not make a cite printed.
  const visible = (text) => text.replace(/[;.,]?\uE000[\uE010-\uE019]+\uE001[;.,]?/g, "").trim().length > 0;
  // Change the name conjunction only while citeproc renders a narrative
  // subject. Its author-only path still owns et al., localization and names.
  const narrativeSubject = new WeakSet();
  const inheritOpt = CSL.Engine.prototype.inheritOpt;
  CSL.Engine.prototype.inheritOpt = function (token, name, ...args) {
    const value = inheritOpt.call(this, token, name, ...args);
    return name === "and" && value === "symbol" && narrativeSubject.has(this) ? "text" : value;
  };
  const getCite = CSL.getCite;
  const renderCite = (engine, args) => {
    if (!args[1]?.["narrative-subject"]) return getCite.apply(engine, args);
    narrativeSubject.add(engine);
    try { return getCite.apply(engine, args); }
    finally { narrativeSubject.delete(engine); }
  };
  CSL.getCite = function (...args) {
    const capture = observation;
    if (!this.tmp.just_looking && this.tmp.area === "bibliography") step?.(1);
    if (!capture || capture.engine !== this || this.tmp.just_looking || this.tmp.area !== capture.area) return renderCite(this, args);
    const parent = this.output.current.value();
    const children = Array.isArray(parent) ? parent : parent?.blobs;
    if (!Array.isArray(children)) throw unverified;
    const offset = children.length;
    const result = renderCite(this, args);
    if (this.output.current.value() !== parent) throw unverified;
    const pending = children.slice(offset);
    const identity = String(args[0].id);
    const occurrence = capture.occurrences.get(identity) ?? 0;
    capture.occurrences.set(identity, occurrence + 1);
    const indices = capture.indices.get(identity);
    const owner = args[1]?.["ibis-order"] ?? indices?.[Math.min(occurrence, indices.length - 1)];
    for (const root of pending) if (root && typeof root === "object") capture.roots.set(root, owner);
    let printed = false;
    const yearOnly = capture.format === "text" && args[1]?.["year-only"];
    const issued = args[0].issued;
    let formattedYear = false;
    let noDate = false;
    while (pending.length) {
      const node = pending.pop();
      const value = typeof node === "string" ? node : typeof node?.blobs === "string" ? node.blobs : null;
      if (value !== null) {
        printed ||= visible(value);
        if (yearOnly) {
          // CSL.Blob preserves the term token's identity after localization and
          // text formatting. Unrelated source text cannot supply this metadata.
          noDate ||= node.strings?.term === "no date" && visible(value);
          // Date-part blobs retain the style's year form (for example, 26).
          if (node.strings?.name === "year") {
            const format = CSL.Util.Dates.year[node.strings.form ?? "long"];
            const expected = issued?.literal ?? (issued?.year !== undefined && typeof format === "function" && format(this, Math.abs(Number(issued.year))));
            formattedYear ||= Boolean(expected) && (issued?.literal ? value.includes(expected) : value.split(/\D+/).includes(String(expected)));
          }
        }
      } else if (node && Array.isArray(node.blobs)) for (const child of node.blobs) pending.push(child);
    }
    if (!printed && !args[1]?.["narrative-tail"]) throw unverified;
    if (yearOnly) {
      // citeproc uses zero as its undated year sentinel.
      if (issued?.literal || (issued?.year !== undefined && Number(issued.year) !== 0)) {
        if (!formattedYear) throw unverified;
      } else if (!noDate) throw unverified;
    }
    const id = String(args[0].id);
    capture.seen.set(id, (capture.seen.get(id) ?? 0) + 1);
    return result;
  };
  // An author-only style can have no parenthetical material without a
  // locator. Accept citeproc's empty result only for that narrative tail.
  const getCitationCluster = CSL.getCitationCluster;
  const writeCluster = function (list, citation) {
    if (!(list.length === 1 && list[0][1]?.["narrative-tail"])) return getCitationCluster.call(this, list, citation);
    const extensions = this.opt.development_extensions;
    const previous = extensions.throw_on_empty;
    extensions.throw_on_empty = false;
    try {
      const result = getCitationCluster.call(this, list, citation);
      return result === "[NO_PRINTED_FORM]" ? "" : result;
    } finally { extensions.throw_on_empty = previous; }
  };
  CSL.getCitationCluster = function (list, citation) {
    if (!owners?.has(citation?.citationID)) return writeCluster.call(this, list, citation);
    const indices = new Map();
    citation.citationItems.forEach(({ id }, index) => indices.set(String(id), [...indices.get(String(id)) ?? [], index]));
    const capture = observed(this, "html", "citation", indices, true);
    const count = citation.citationItems.length;
    let texts;
    observation = capture;
    remember.observed = { read: () => ownedText(this, capture, count), write: (known) => { texts = known; } };
    try {
      const result = writeCluster.call(this, list, citation);
      // A later citation can change this one's names or year; the last text stands.
      owners.set(citation.citationID, texts ?? ownedText(this, capture, count));
      return result;
    } finally { observation = remember.observed = null; }
  };
  // A local style can also be called "apa". Only the bundled rules are
  // known to build the same entry before each format is applied. Repeated
  // author substitution and column widths can depend on formatted output.
  let apaXml;
  const shareBibliography = (request, source, { opt }) => request.style === "apa"
    && source === (apaXml ??= globalThis.__ibisApaXml?.())
    && !opt["second-field-align"] && opt["subsequent-author-substitute"] === undefined;
  // Each serializer changes range status, delimiters and affixes on numeric
  // leaves. Keep their initial values before text runs, including the methods
  // for collapsing a range. Text, decorations and formatters can be shared.
  const copyNumber = (blob) => Object.assign(Object.create(CSL.NumericBlob.prototype), blob, { strings: { ...blob.strings } });
  const reusable = (blobs, numbers) => blobs.every((blob, index) => {
    if (!blob?.strings || blob.strings.first_blob || blob.particle || blob.new_locale) return false;
    if (blob.num !== undefined) {
      if (!(blob instanceof CSL.NumericBlob) || typeof blob.blobs !== "string") return false;
      numbers.push({ blobs, index, original: blob, initial: copyNumber(blob) });
    }
    return typeof blob.blobs === "string" || Array.isArray(blob.blobs) && reusable(blob.blobs, numbers);
  });
  const serialize = CSL.Output.Queue.prototype.string;
  const singleEntry = (result) => Array.isArray(result) && result.length === 1
    && typeof result[0] === "string" && result[0] !== "";
  const otherFormats = (capture, blobs, numbers) => {
    const state = capture.engine;
    const { mode } = state.opt, { decorate } = state.fun;
    try {
      // Only the text walk owns the entry and counts its cites.
      observation = null;
      for (const other of capture.also) {
        for (const number of numbers) number.blobs[number.index] = copyNumber(number.initial);
        state.opt.mode = other.format;
        state.fun.decorate = other.decorate;
        const entry = serialize.call(state.output, state, blobs);
        if (!singleEntry(entry)) return null;
        other.entries.push(entry[0]);
      }
      return capture.also;
    } finally {
      for (const number of numbers) number.blobs[number.index] = number.original;
      state.opt.mode = mode;
      state.fun.decorate = decorate;
      observation = capture;
    }
  };
  CSL.Output.Queue.prototype.string = function (state, blobs, parent) {
    const capture = observation;
    const owner = capture?.own && blobs.length === 1 ? capture.roots.get(blobs[0]) : undefined;
    const entry = capture?.also && parent === undefined && state === capture.engine && this === state.output;
    const numbers = entry && [];
    if (entry && (blobs.length !== 1 || blobs[0]?.levelname !== "bib_entry" || !reusable(blobs, numbers))) capture.also = null;
    const result = serialize.call(this, state, blobs, parent);
    if (entry && capture.also) capture.also = singleEntry(result) ? otherFormats(capture, blobs, numbers) : null;
    if (owner !== undefined) {
      const parts = typeof result === "string" ? [result] : result;
      if (!Array.isArray(parts)) throw unverified;
      capture.parts.push({ item: owner, parts: [...parts] });
    }
    return result;
  };
  // These are the processor's final serialized chunks, not searches for source
  // names/years. Shared layout punctuation remains unowned. Full reconstruction
  // and one appearance per cite are validated again at the Rust boundary.
  const spans = (text, parts) => {
    const nodes = [];
    let offset = 0;
    for (const part of parts) {
      const start = text.indexOf(part.text, offset);
      if (start < 0) throw unverified;
      if (start > offset) nodes.push({ item: null, text: text.slice(offset, start) });
      nodes.push({ item: part.item, text: part.text });
      offset = start + part.text.length;
    }
    if (offset < text.length) nodes.push({ item: null, text: text.slice(offset) });
    return nodes;
  };
  // Affixes reach citeproc as inert placeholders; each is written here as the
  // person typed it, escaped and styled by citeproc's own output format, with
  // the spacing citeproc would add. A placeholder that is missing or repeated
  // means the processor moved or dropped an affix, so nothing is shown.
  const styleTemplates = [["italic", "@font-style/italic"], ["bold", "@font-weight/bold"]];
  const scriptTemplates = { superscript: "@vertical-align/sup", subscript: "@vertical-align/sub" };
  const writeAffixes = (engine, format, output, affixes) => {
    const formatter = CSL.Output.Formats[format];
    for (const affix of affixes) {
      const plain = affix.runs.map((run) => run.text).join("");
      let written = affix.runs.map((run) => {
        let text = formatter.text_escape(run.text.replace(/\s+/g, " "));
        const templates = styleTemplates.filter(([flag]) => run[flag]).map(([, name]) => name);
        if (scriptTemplates[run.script]) templates.push(scriptTemplates[run.script]);
        for (const name of templates) {
          if (typeof formatter[name] === "string") text = formatter[name].replace("%%STRING%%", () => text);
        }
        return text;
      }).join("");
      if (affix.kind === "prefix" && CSL.checkPrefixSpaceAppend(engine, plain).endsWith(" ") && !/\s$/.test(plain)) written += " ";
      if (affix.kind === "suffix" && CSL.checkSuffixSpacePrepend(engine, plain) !== plain) written = " " + written;
      const parts = output.split(formatter.text_escape(affix.placeholder));
      if (parts.length !== 2) throw unverified;
      output = parts.join(written);
    }
    return output;
  };
  // A narrative citation is the author as the sentence's subject, then the
  // rest of the cite with the author suppressed: Taylor (2026, p. 12). The
  // prefix goes before the name; the locator and suffix stay in the cite.
  const narrativeParts = ({ narrative, prefix, suffix, locator, label, ...cite }) => [
    { ...cite, prefix, "author-only": true, "suppress-author": false, "narrative-subject": true },
    { ...cite, suffix, locator, label, "suppress-author": true, "author-only": false, "narrative-tail": true },
  ];
  const joinNarrative = (parts) => parts.filter(Boolean).join(" ");
  // makeCitationCluster omits the grouped author sort used in documents.
  // When names have had to expand, let the document processor order this
  // one cluster too, before collecting the runs for the card and copies.
  const expandedOrder = (engine, cites) => {
    if (!engine.opt.grouped_sort || !engine.citation_sort.tokens.length || cites.length < 2) return;
    const records = cites.map(({ id }) => engine.registry.registry[id]);
    const seen = new Set();
    if (!records.some(record => {
      if (!(record.disambig.names[0] > 1)) return false;
      if (seen.has(record.ambig)) return true;
      seen.add(record.ambig);
      return false;
    })) return;
    const citation = {
      citationID: "ibis-selection",
      citationItems: cites.map((cite, index) => ({ ...cite, "ibis-order": index })),
      properties: { noteIndex: 0, unsorted: false },
    };
    engine.process_CitationCluster = () => "";
    try {
      engine.processCitationCluster(citation, [], [], CSL.ASSUME_ALL_ITEMS_REGISTERED);
    } finally {
      delete engine.process_CitationCluster;
    }
    return citation.sortedItems.map(([, cite]) => cite["ibis-order"]);
  };
  const cluster = (engine, cites, order) => {
    const make = (list) => {
      const output = engine.makeCitationCluster(order ? order.map(index => list[index]) : list);
      if (engine.tmp.citation_errors.length) throw unverified;
      return output;
    };
    if (!(cites.length === 1 && cites[0].narrative)) return make(cites);
    return joinNarrative(narrativeParts(cites[0]).map((part) => make([part])));
  };
  // Numeric locators remain NumberBlobs until the processor's final range
  // pass. Serialize copies of those now-final leaves only; no cite tree is
  // evaluated again, and no processor blob changes.
  const leafText = (engine, part) => part.parts.map((leaf) => typeof leaf === "string" ? leaf : engine.output.renderBlobs([
    { ...leaf, strings: { ...leaf.strings }, decorations: [...leaf.decorations], checkNext: null, checkLast: null },
  ])).join("");
  // Every digit, or with none every letter, moved up by one to five, or down
  // where that would leave the row. Numbering and labels keep their shape.
  const shiftedLocator = (value, by = 1) => {
    const move = (pattern, last) => value.replace(pattern, (sign) =>
      String.fromCharCode(sign.charCodeAt(0) + (sign.toLowerCase().charCodeAt(0) + by > last.charCodeAt(0) ? -by : by)));
    return /[0-9]/.test(value) ? move(/[0-9]/g, "9") : move(/[A-Za-z]/g, "z");
  };
  // The text each cite owns, without the cluster's shared punctuation.
  const ownedText = (engine, capture, count) => {
    const texts = Array(count).fill("");
    for (const part of capture.parts) if (part.item !== undefined && part.item !== null) texts[part.item] += leafText(engine, part);
    return texts;
  };
  // One processor, set up as Zotero sets up its own (Zotero.Style.getCiteProc):
  // URLs and DOIs are links in HTML, and names arrive already split by their
  // reader, so the processor never parses them again and a quoted "de Vries"
  // stays one family name.
  const newEngine = (request, style) => {
    const engine = new CSL.Engine({ retrieveLocale: __ibisLocaleXml, retrieveItem: (id) => activeItems.get(id), uppercase_subtitles: request.sentence_titles }, style, request.locale ?? undefined, request.locale !== null);
    engine.opt.development_extensions.throw_on_empty = true;
    engine.opt.development_extensions.wrap_url_and_doi = true;
    engine.opt.development_extensions.parse_names = false;
    return engine;
  };
  const oneLine = (text) => text.replace(/\s*\n\s*/g, " ").trim();
  const entryLines = (entries) => entries.map(oneLine).join("\n");
  // Each bibliography entry ends its paragraph, the last too: Word gives an
  // unended last paragraph its document's own spacing and indent.
  const wrapRtf = (text, bibliography) => `{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Times New Roman;}}\\f0\n${bibliography ? text.split("\n").map((entry) => `${entry}\\par`).join("\n") : text}\n}`;
  // One document's citations as one sequence: its own engine and unchanged
  // style, so numbering, year letters, first and subsequent citations and a
  // note style's notes follow the document's order and its note numbers. A
  // narrative citation is the author, then the rest with the author
  // suppressed, as `cluster` writes it.
  //
  // The processor's own `rebuildProcessorState` adds the citations one at a
  // time and works out every earlier citation's position again each time, so
  // its work grows with the square of a thesis's citations. Here the same
  // functions read every citation first, work out all positions once, and then
  // write each citation once.
  const noteNumbers = ["first-reference-note-number", "first-container-reference-note-number"];
  // In notes the processor moves the locator between cases of one title as
  // it writes them, which the next note's position then depends on.
  const movesLocators = (engine, citations) => engine.opt.xclass === "note" && citations.some(({ citationItems }) => {
    const cases = citationItems.map(({ id }) => activeItems.get(id)).filter((item) => item?.type === "legal_case");
    return new Set(cases.map((item) => item.title)).size < cases.length;
  });
  const wholeDocument = (engine, citations, mode) => {
    const registry = engine.registry.citationreg;
    const previous = engine.opt.mode;
    const texts = [];
    const read = (citation, before) => engine.processCitationCluster(citation, before, [], CSL.ASSUME_ALL_ITEMS_REGISTERED);
    remember.fill(engine, () => engine.updateItems([...new Set(citations.flatMap((citation) => citation.citationItems.map((cite) => cite.id)))]));
    engine.setOutputFormat(mode);
    engine.process_CitationCluster = () => "";
    engine.disambiguate.run = () => {};
    const unsorted = citations.map((citation) => citation.properties.unsorted);
    try {
      const last = citations.at(-1);
      for (const citation of citations) if (citation !== last) read(citation, []);
      for (const citation of citations) {
        registry.citationById[citation.citationID] = citation;
        // Its cites are in order already; a changed position must not sort them again.
        if (citation !== last) citation.properties.unsorted = true;
      }
      if (last) read(last, citations.slice(0, -1).map((citation) => [citation.citationID, citation.properties.noteIndex]));
    } finally {
      delete engine.process_CitationCluster;
      delete engine.disambiguate.run;
      citations.forEach((citation, index) => { citation.properties.unsorted = unsorted[index]; });
    }
    const write = (citation) => {
      const { index, noteIndex } = citation.properties;
      Object.assign(engine.tmp, { citation_pos: index, citation_note_index: noteIndex, citation_id: citation.citationID });
      texts[index] = engine.process_CitationCluster(citation.sortedItems, citation);
    };
    // What a reference has been cited as so far settles how look-alikes are
    // told apart, so that is counted again as the citations are written.
    const counted = engine.opt.xclass === "note" && engine.opt.has_disambiguate;
    const seen = new Map();
    for (const record of Object.values(engine.registry.registry)) for (const name of ["citation-count", ...noteNumbers]) delete record[name];
    for (const citation of citations) {
      engine.tmp.citation_errors = [];
      const again = new Set(), ambiguous = new Set();
      for (const [{ id }, cite] of citation.sortedItems) {
        const record = engine.registry.registry[id];
        const citing = seen.get(id) ?? seen.set(id, new Set()).get(id);
        citing.add(citation);
        if (counted && record["citation-count"] !== citing.size) {
          record["citation-count"] = citing.size;
          if (citing.size < 3) {
            ambiguous.add(record.ambig);
            for (const earlier of citing) again.add(earlier);
          }
        }
        for (const name of noteNumbers) if (cite[name]) record[name] = cite[name];
      }
      for (const id of Object.keys(engine.tmp.taintedItemIDs)) for (const earlier of seen.get(id) ?? []) again.add(earlier);
      for (const key of ambiguous) engine.disambiguate.run(key);
      // Writing a name can show that it needs more of the given name wherever
      // it stands; the processor writes those citations again with the next.
      for (const earlier of again) {
        if (earlier === citation) continue;
        if (!earlier.properties.unsorted) {
          for (const entry of earlier.sortedItems) entry[1].sortkeys = CSL.getSortKeys.call(engine, entry[0], "citation_sort");
          earlier.sortedItems.sort(engine.citation.srt.compareCompositeKeys);
        }
        write(earlier);
      }
      engine.tmp.taintedItemIDs = {};
      write(citation);
    }
    engine.setOutputFormat(previous);
    return texts;
  };
  const document = (request, source) => {
    if (!items.open(request)) return JSON.stringify({ status: "refused" });
    engines.clear();
    try {
      const citations = [];
      const add = (citationItems, noteIndex, unsorted) => {
        citations.push({ citationID: `ibis-${citations.length}`, citationItems: citationItems.map((cite, index) => ({ ...cite, "ibis-order": index })), properties: { noteIndex, unsorted } });
        return citations.length - 1;
      };
      const typed = new Map((request.affixes ?? []).map((affix) => [affix.placeholder, affix]));
      const groups = request.clusters.map(({ items: indices, note, unsorted }) => {
        if (!Number.isInteger(note) || note < 0 || typeof unsorted !== "boolean") throw unverified;
        // A citation numbers its own affixes, so one more elsewhere in the
        // document leaves it as it was.
        const affixes = [];
        const cites = indices.map((index) => {
          if (!request.cites[index]) throw unverified;
          const cite = { ...request.cites[index] };
          for (const kind of ["prefix", "suffix"]) {
            if (!cite[kind]) continue;
            const affix = typed.get(cite[kind]);
            if (!affix) throw unverified;
            const digits = Array.from(String(affixes.length), (digit) => String.fromCharCode(0xE010 + Number(digit))).join("");
            cite[kind] = cite[kind].replace(/[\uE010-\uE019]+/, digits);
            affixes.push({ ...affix, placeholder: cite[kind] });
          }
          return cite;
        });
        if (!(cites.length === 1 && cites[0].narrative)) return { affixes, parts: [add(cites, note, unsorted)] };
        return { affixes, parts: narrativeParts(cites[0]).map((part) => add([part], note, unsorted)) };
      });
      const located = citations.filter(({ citationItems }) => citationItems.some((cite) => cite.locator !== undefined));
      const total = citations.length * (located.length ? 2 : 1) + request.items.length;
      let done = 0;
      step = (written) => globalThis.__ibisMoved?.(done = Math.min(done + written, total), total);
      const write = (list) => {
        const create = () => newEngine(request, source);
        let engine = remember.begin(create, [request.locale, request.sentence_titles, literalLessThan], source, activeItems.values());
        const fromNothing = movesLocators(engine, list);
        if (fromNothing) {
          remember.end();
          engine = create();
        }
        const texts = owners = new Map(located.map(({ citationID }) => [citationID, null]));
        try {
          const written = fromNothing ? engine.rebuildProcessorState(list, "html", []).map(([, , text]) => text) : wholeDocument(engine, list, "html");
          if (engine.tmp.citation_errors.length) throw unverified;
          return { engine, written, texts };
        } finally { owners = null; }
      };
      // A citation number, year, affix or another cite's page cannot prove
      // that a locator printed. Write the same document with other locators of
      // the same shape, comparing only the text each cite owns, as on the
      // selection path below. "Ibid." alone stands for the same page as before
      // and must not stay, so each cite moves by another step than the cites of
      // the same work that citeproc can compare it with: those before it in its
      // citation, and those of the last citation in a note, or in the text.
      const steps = new Map();
      const shifted = located.length && write(citations.map((citation) => ({
        ...citation, properties: { ...citation.properties },
        citationItems: citation.citationItems.map(({ locator, label, ...bare }, index) => {
          const place = citation.properties.noteIndex > 0;
          const [last, own] = index ? steps.get(place) : [steps.get(place)?.[1] ?? [], []];
          steps.set(place, [last, own]);
          const taken = [...last, ...own].filter(([id]) => id === bare.id).map(([, by]) => by);
          const by = [1, 2, 3, 4].find((by) => !taken.includes(by)) ?? 5;
          own.push([bare.id, by]);
          if (locator === undefined) return bare;
          const other = shiftedLocator(locator, by);
          // A sign without a next one is repeated instead.
          return { ...bare, label, locator: other === locator ? locator.repeat(by + 1) : other };
        }),
      }))).texts;
      const { engine, written, texts } = write(citations);
      const out = groups.map(({ affixes, parts }) => {
        const html = joinNarrative(parts.map((index) => {
          const text = written[index];
          if (typeof text !== "string") throw unverified;
          return text;
        }));
        return writeAffixes(engine, "html", html, affixes);
      });
      const unprinted_locators = [];
      if (located.length) for (const [groupIndex, { parts }] of groups.entries()) {
        for (const part of parts) {
          const { citationID, citationItems } = citations[part];
          citationItems.forEach((cite, index) => {
            if (cite.locator !== undefined && texts.get(citationID)?.[index] === shifted.get(citationID)?.[index]) unprinted_locators.push(request.clusters[groupIndex].items[index]);
          });
        }
      }
      engine.setOutputFormat("html");
      engine.output.checkNestedBrace = undefined;
      // A record the bibliography prints as nothing is one the style leaves
      // out, as Chicago's notes leave out private documents and interviews;
      // its notes still cite it, so the document's citations still stand.
      const bibliography = engine.makeBibliography();
      const firstCites = new Map();
      request.cites.forEach(({ id }, index) => { if (!firstCites.has(String(id))) firstCites.set(String(id), index); });
      return JSON.stringify({
        status: "rendered",
        citations: out,
        entries: bibliography ? bibliography[1] : [],
        // The first cite of each entry's reference, so a client can name it.
        entry_items: bibliography ? bibliography[0].entry_ids.map(([id]) => firstCites.get(String(id))) : [],
        hanging_indent: Boolean(bibliography && bibliography[0].hangingindent),
        unprinted_locators,
      });
    } catch (error) {
      // A citation the style prints as nothing refuses the document, like any
      // citation Ibis cannot verify. Resource limits still surface as themselves.
      const refused = error === unverified || error instanceof TypeError
        || (error?.name === "Error" && error.message === "citation formatting failed");
      if (!refused) throw error;
      return JSON.stringify({ status: "refused" });
    } finally {
      observation = step = null;
      remember.end();
      items.close();
    }
  };
  const citationEngine = (request, source) => {
    const key = JSON.stringify([request.style, request.locale, request.keep_order, request.sentence_titles, source]);
    let engine = engines.get(key);
    if (!engine) {
      // Keep one warm style, rather than eight independent item registries.
      engines.clear();
      const tree = CSL.parseXml(source);
      const citation = tree.children.find(node => node.name === "citation");
      if (citation?.attrs["disambiguate-add-year-suffix"] === "true") citation.attrs["disambiguate-add-year-suffix"] = "false";
      if (request.numeric) {
        const macros = new Map(tree.children.filter((node) => node.name === "macro").map((node) => [node.attrs.name, node]));
        const copies = new Map();
        let serial = 0;
        // A selected bibliography cannot know a document's citation numbers.
        // Use the processor's XML tree so quoting and affixes do not matter.
        for (const bibliography of tree.children.filter((node) => node.name === "bibliography")) {
          delete bibliography.attrs["second-field-align"];
          const pending = bibliography.children.filter((node) => node.name === "layout");
          while (pending.length) {
            const node = pending.pop();
            const number = (child) => child.name === "text" && child.attrs.variable === "citation-number";
            // A number that opens the entry takes its separator with it: the
            // next element's leading ". " only ever followed the number.
            if (node.name === "layout" && node.children[0] && number(node.children[0]) && node.children[1]?.attrs?.prefix) {
              node.children[1].attrs.prefix = node.children[1].attrs.prefix.replace(/^[\s.,;:]+/, "");
            }
            node.children = node.children.filter((child) => !number(child));
            for (const child of node.children) {
              const called = child.attrs?.macro;
              if (macros.has(called)) {
                if (!copies.has(called)) {
                  // Shared citation and sort macros keep their original numbers.
                  const copy = JSON.parse(JSON.stringify(macros.get(called)));
                  let name;
                  do { name = `ibis-bibliography-${serial++}`; } while (macros.has(name));
                  copy.attrs.name = name;
                  macros.set(name, copy);
                  copies.set(called, name);
                  tree.children.push(copy);
                  pending.push(copy);
                }
                child.attrs.macro = copies.get(called);
              }
              if (child.children) pending.push(child);
            }
          }
        }
      }
      engine = newEngine(request, tree);
      if (request.keep_order) engine.citation_sort.tokens = [];
      engines.set(key, engine);
    }
    return { key, engine };
  };
  globalThis.__ibisWarm = (style, locale, numeric, sentence_titles, source) => {
    citationEngine({ style, locale: locale ?? null, numeric, sentence_titles, keep_order: false }, source);
  };
  globalThis.__ibisFormat = (request, source, includeRtf = true) => {
    if (request.clusters) return document(request, source);
    const converted = items.open(request);
    if (!converted) return JSON.stringify({ status: "refused" });
    const { key, engine } = citationEngine(request, source);
    const outputs = { status: "rendered" };
    const indices = new Map();
    request.cites.forEach((cite, index) => indices.set(cite.id, [...indices.get(cite.id) ?? [], index]));
    let owned = null;
    const expected = new Map();
    for (const cite of request.cites) expected.set(cite.id, request.bibliography ? 1 : (expected.get(cite.id) ?? 0) + (cite.narrative ? 2 : 1));
    try {
      // Register and disambiguate the selected records once for all requested
      // representations.
      engine.setOutputFormat("text");
      engine.updateItems(request.items.map((item) => item.id));
      const order = !request.bibliography && !request.keep_order && expandedOrder(engine, request.cites);
      if (order) {
        // This processor now holds a document. Keep the established order
        // for every representation and discard the processor afterwards.
        engines.delete(key);
        engine.citation_sort.tokens = [];
      }
      const formats = includeRtf ? ["text", "html", "rtf"] : ["text", "html"];
      for (const format of formats) {
        engine.setOutputFormat(format);
        const capture = observed(engine, format, request.bibliography ? "bibliography" : "citation", indices, format === "text");
        observation = capture;
        let output;
        if (request.bibliography) {
          // The processor creates its nested-bracket flipper only while writing a
          // citation, then leaves it for the bibliography. Without this, a note
          // style's entries depend on what this engine last cited: "(2026]".
          engine.output.checkNestedBrace = undefined;
          if (format === "text" && shareBibliography(request, source, engine.bibliography)) {
            capture.also = formats.slice(1).map((format) => ({ format, decorate: CSL.Mode(format), entries: [] }));
          }
          const bibliography = engine.makeBibliography();
          if (!bibliography || bibliography[0].bibliography_errors.length) throw unverified;
          if (capture.also && (bibliography[1].length !== expected.size
              || capture.also.some(({ entries }) => entries.length !== expected.size))) capture.also = null;
          if (format === "text") outputs.text_parts = bibliography[1];
          if (format === "html" || capture.also) {
            // How the style lays entries out; the formatter writes it as Zotero does.
            const [layout] = bibliography;
            const destination = capture.also ? capture : outputs;
            destination.layout = {
              hanging_indent: Boolean(layout.hangingindent),
              line_spacing: layout.linespacing,
              entry_spacing: layout.entryspacing,
              second_field_align: layout["second-field-align"] || null,
              max_offset: layout.maxoffset,
            };
          }
          output = entryLines(bibliography[1]);
          if (format === "text") {
            outputs.spans = [];
            bibliography[1].forEach((part, index) => {
              const ids = bibliography[0].entry_ids[index];
              if (ids.length !== 1) throw unverified;
              if (index) outputs.spans.push({ item: null, text: "\n" });
              const occurrences = indices.get(String(ids[0]));
              if (!occurrences?.length) throw unverified;
              occurrences.forEach((item, occurrence) => outputs.spans.push({ item, text: occurrence ? "" : oneLine(part) }));
            });
          }
        } else {
          output = cluster(engine, request.cites, order);
          output = writeAffixes(engine, format, output, request.affixes ?? []);
          if (format === "text") {
            owned = ownedText(engine, capture, request.cites.length);
            const parts = capture.parts.map((part) => {
              const text = leafText(engine, part);
              return { item: part.item, text: writeAffixes(engine, format, text, (request.affixes ?? []).filter((affix) => text.includes(affix.placeholder))) };
            });
            outputs.spans = spans(output, parts);
          }
        }
        observation = null;
        if (capture.seen.size !== expected.size || [...expected].some(([id, count]) => capture.seen.get(id) !== count)) throw unverified;
        outputs[format] = format === "rtf" ? wrapRtf(output, request.bibliography) : output;
        if (capture.also) {
          outputs.layout = capture.layout;
          for (const { format, entries } of capture.also) {
            const value = entryLines(entries);
            outputs[format] = format === "rtf" ? wrapRtf(value, true) : value;
          }
          break;
        }
      }
      if (!request.bibliography) {
        // A style can print a locator for some types or forms only. The
        // evidence is the cite's own text: if it reads the same without the
        // locator, the locator was left out. Shared punctuation, which can
        // change when cites group differently, is not part of it.
        engine.setOutputFormat("text");
        outputs.unprinted_locators = request.cites.flatMap((cite, index) => {
          if (cite.locator === undefined) return [];
          // The same locator with another value of the same shape: if the
          // cite reads the same, its value was not printed. Leaving it out
          // instead would miss a style that prints the record's own page.
          const { locator, label, ...bare } = cite;
          const other = shiftedLocator(locator);
          const without = other === locator ? bare : { ...cite, locator: other };
          let same;
          const capture = observed(engine, "text", "citation", indices, true);
          observation = capture;
          try {
            cluster(engine, request.cites.map((other, at) => at === index ? without : other), order);
            same = ownedText(engine, capture, request.cites.length)[index] === owned[index];
          } catch (error) {
            const refused = error === unverified || error instanceof TypeError
              || (error?.name === "Error" && error.message === "citation formatting failed");
            if (!refused) throw error;
            // Nothing prints without it, so the locator printed. The outputs
            // above are final, but this engine is never reused.
            engines.delete(key);
            same = false;
          } finally {
            observation = null;
          }
          return same ? [index] : [];
        });
      }
    } catch (error) {
      // A partially evaluated engine must never be reused after a refusal.
      engines.delete(key);
      // A style the processor cannot run on this record refuses it, like any
      // citation Ibis cannot verify. Resource limits still surface as themselves.
      if (error !== unverified && !(error instanceof TypeError)) throw error;
      return JSON.stringify({ status: "refused" });
    } finally {
      observation = null;
      // No cached engine keeps the last request's source records alive.
      items.close();
      engine.updateItems([]);
    }
    outputs.coverage = request.cites.map((_, index) => index);
    return JSON.stringify(outputs);
  };
})();
