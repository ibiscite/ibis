// What the processor worked out for one document is remembered for the next
// time that document is formatted, so one more citation in a thesis costs its
// own work and not every other citation's again.
//
// The processor still does every step in its own order. Only the writing of
// one piece (a citation, an entry, a sort key, a cite compared with its
// look-alikes) is skipped, when everything that piece read is the same as when
// it was written: the reference, how it is cited, and each answer the register
// of names gave along the way. A piece that read anything else is written
// again. `tests/remember.rs` holds random edits against writing from nothing.
//
// The proof covers what CSL 1.0.2 lets a style do. The processor knows more,
// such as counting a book's cited chapters; a style that uses any of it is
// written from nothing every time.
(() => {
  "use strict";
  // Documents of a few styles, as when a person tries one after the other, and the pieces of their last few versions.
  const STYLES = 4, VERSIONS = 8;
  const styles = new Map();
  let memory = null; // the style and engine at work, or nothing
  let reading = null; // what the piece being written has read
  let entry = null; // the bibliography entry being written
  const copy = (value) => JSON.parse(value);

  const words = (text) => new Set(text.trim().split(/\s+/));
  const ELEMENTS = words(`bibliography choose citation date date-part else else-if et-al group if info key label
    layout locale macro multiple name name-part names number single sort style style-options substitute term terms text`);
  const ATTRIBUTES = words(`after-collapse-delimiter and cite-group-delimiter class collapse date-parts default-locale delimiter
    delimiter-precedes-et-al delimiter-precedes-last demote-non-dropping-particle disambiguate disambiguate-add-givenname
    disambiguate-add-names disambiguate-add-year-suffix display entry-spacing et-al-min et-al-subsequent-min
    et-al-subsequent-use-first et-al-use-first et-al-use-last font-style font-variant font-weight form gender gender-form
    givenname-disambiguation-rule hanging-indent initialize initialize-with initialize-with-hyphen is-numeric is-uncertain-date
    limit-day-ordinals-to-day-1 line-spacing locator macro match name name-as-sort-order name-delimiter name-form names-delimiter
    names-min names-use-first names-use-last near-note-distance page-range-format plural position prefix punctuation-in-quote
    quotes range-delimiter second-field-align sort sort-separator strip-periods subsequent-author-substitute
    subsequent-author-substitute-rule suffix term text-case text-decoration type value variable version vertical-align xml:lang
    xmlns year-suffix-delimiter`);
  const VALUES = {
    disambiguate: words("true"), position: words("first subsequent ibid ibid-with-locator near-note"), version: words("1.0 1.0.1 1.0.2"),
  };
  // What a style reads that changes with other citations, or nothing when it
  // does more than CSL. The processor's own reader opens it, as it opens the
  // style it runs, so a name counts however the file spells it.
  const traits = (source) => {
    const { dataObj: style } = CSL.setupXml(source);
    if (style?.name !== "style") return null;
    const read = new Set(), pending = [style];
    while (pending.length) {
      const { name, attrs, children } = pending.pop();
      if (!ELEMENTS.has(name)) return null;
      if (name === "info") continue;
      for (const [attribute, text] of Object.entries(attrs)) {
        if (!ATTRIBUTES.has(attribute)) return null;
        for (const value of words(text)) {
          if (VALUES[attribute] && !VALUES[attribute].has(value)) return null;
          read.add(value);
        }
      }
      for (const child of children) if (typeof child === "object") pending.push(child);
    }
    return { number: read.has("citation-number"), notes: [...read].some((name) => name.endsWith("reference-note-number")) };
  };

  // Building an engine from its style and reading the references into it takes
  // longer than one more citation. So an engine is used again, set back to
  // exactly how it was: every object it leads to holds what it held then, in
  // the same order. Its own style file and callbacks never change.
  const picture = (engine) => {
    const seen = new Set([engine.sys, engine.cslXml]), pending = [engine], objects = [];
    while (pending.length) {
      const object = pending.pop();
      if (object === null || typeof object !== "object" || seen.has(object)) continue;
      seen.add(object);
      if (object instanceof RegExp) {
        objects.push([object, null, object.lastIndex]);
        continue;
      }
      if (object instanceof Map || object instanceof Set) {
        const held = [...object];
        objects.push([object, null, held]);
        for (const each of held) if (object instanceof Map) pending.push(...each); else pending.push(each);
        continue;
      }
      const names = Array.isArray(object) ? null : Object.keys(object);
      const values = names ? names.map((name) => object[name]) : object.slice();
      objects.push([object, names, values]);
      for (const value of values) if (value !== null && typeof value === "object") pending.push(value);
    }
    return objects;
  };
  const setBack = (objects) => {
    for (const [object, names, values] of objects) {
      if (object instanceof RegExp) object.lastIndex = values;
      else if (object instanceof Map) {
        object.clear();
        for (const [key, value] of values) object.set(key, value);
      } else if (object instanceof Set) {
        object.clear();
        for (const value of values) object.add(value);
      } else if (names) {
        const now = Object.keys(object);
        if (now.length !== names.length || now.some((name, index) => name !== names[index])) for (const name of now) delete object[name];
        for (let index = 0; index < names.length; index++) if (object[names[index]] !== values[index]) object[names[index]] = values[index];
      } else {
        object.length = values.length;
        for (let index = 0; index < values.length; index++) if (object[index] !== values[index]) object[index] = values[index];
      }
    }
  };

  // Answers with the engine to write this document with. `memory.filled` says
  // that it holds these references already.
  const begin = (create, style, source, items) => {
    const key = JSON.stringify([style, source]);
    const known = styles.get(key) ?? { traits: traits(source), pieces: new Map(), contents: new Map(), numbers: 0, steps: new Map(), initials: new Map(), version: 0 };
    styles.delete(key);
    styles.set(key, known);
    if (styles.size > STYLES) styles.delete(styles.keys().next().value);
    memory = null;
    if (!known.traits) return create();
    known.version++;
    const numbers = new Map(), ids = new Map();
    for (const { id, ...content } of items) {
      // Two references may hold the same words; each is still its own.
      const base = JSON.stringify(content);
      let text = base;
      for (let twin = 1; ; twin++) {
        // A number is never given to other words, even once these are forgotten.
        const own = known.contents.get(text) ?? { number: known.numbers++ };
        if (!ids.has(own.number)) {
          known.contents.set(text, own);
          own.version = known.version;
          numbers.set(id, own.number);
          ids.set(own.number, id);
          break;
        }
        text = `${base}${twin}`;
      }
    }
    if (!known.engine) {
      const engine = create();
      // The register reads names through the writer of the last cite; before the
      // first one there is none.
      engine.nameOutput ??= new CSL.NameOutput(engine, {});
      const { addname, evalname } = engine.registry.namereg;
      known.engine = { engine, addname, evalname, empty: picture(engine), filled: null };
    }
    const { engine, addname, evalname, empty, filled } = known.engine;
    const holding = JSON.stringify([...numbers]);
    const again = filled?.holding === holding;
    setBack(again ? filled.objects : empty);
    if (again) for (const step of filled.told) step.taken = known.version;
    const names = engine.registry.namereg;
    // One step is one question or name; the pieces that took it share it.
    const step = (parts) => {
      const key = JSON.stringify(parts);
      const step = known.steps.get(key) ?? { taken: 0 };
      if (!step.taken) known.steps.set(key, step);
      return step;
    };
    memory = { engine, known, numbers, ids, holding, filled: again, told: [], changes: 0, ...known.traits };
    names.addname = function (id, name, place) {
      if (memory?.engine !== engine) return addname.call(this, id, name, place);
      const taken = Object.assign(step([numbers.get(id), place, name]), { item: numbers.get(id), name, place });
      reading?.push(taken);
      return tell(taken, id);
    };
    names.evalname = function (id, name, ...asked) {
      if (memory?.engine !== engine) return evalname.call(this, id, name, ...asked);
      const { area } = engine.tmp;
      const taken = Object.assign(step([numbers.get(id), asked, name, area]), { item: numbers.get(id), name, asked, area });
      const answer = ask(taken, id);
      reading?.push(taken, answer);
      return answer;
    };
    const tell = memory.tell = (taken, id) => {
      if (taken.taken === known.version) return undefined;
      taken.taken = known.version;
      memory.told.push(taken);
      memory.changes++;
      return addname.call(names, id, taken.name, taken.place);
    };
    const ask = memory.ask = (taken, id) => {
      // The register answers by the names it holds, by whether it holds the
      // reference yet and by what is being written.
      const held = Boolean(engine.registry.registry[id]);
      if (taken.taken !== known.version || taken.changes !== memory.changes || taken.held !== held) {
        const { area } = engine.tmp;
        engine.tmp.area = taken.area;
        const answer = evalname.call(names, id, taken.name, ...taken.asked);
        engine.tmp.area = area;
        Object.assign(taken, { answer, held, taken: known.version, changes: memory.changes });
      }
      return taken.answer;
    };
    return engine;
  };
  // Reads the references into the engine, unless it holds them.
  const fill = (engine, read) => {
    if (memory?.engine !== engine) return read();
    if (memory.filled) return undefined;
    read();
    const { holding, told } = memory;
    memory.known.engine.filled = { holding, told, objects: picture(engine) };
    memory.filled = true;
    return undefined;
  };
  const end = () => {
    if (!memory) return;
    const { known } = memory;
    for (const [key, pieces] of known.pieces) {
      const kept = pieces.filter((piece) => known.version - piece.version < VERSIONS);
      if (kept.length) known.pieces.set(key, kept); else known.pieces.delete(key);
    }
    for (const [key, step] of known.steps) if (known.version - step.taken >= VERSIONS) known.steps.delete(key);
    for (const [key, content] of known.contents) if (known.version - content.version >= VERSIONS) known.contents.delete(key);
    memory = reading = entry = null;
  };

  // Ask the register of names everything this piece asked it, in that order,
  // telling it the names this piece told it.
  const holds = (piece) => {
    const { known: { version }, ids, tell, ask } = memory;
    if (piece.held === version && piece.changes === memory.changes) return true;
    const before = memory.changes;
    for (let at = 0; at < piece.reading.length; at++) {
      const step = piece.reading[at];
      if (step.asked === undefined) tell(step, ids.get(step.item));
      else if (ask(step, ids.get(step.item)) !== piece.reading[++at]) return false;
    }
    if (memory.changes === before) Object.assign(piece, { held: version, changes: before });
    return true;
  };
  const find = (key) => {
    const piece = memory.known.pieces.get(key)?.find(holds);
    if (!piece) return null;
    piece.version = memory.known.version;
    reading?.push(...piece.reading);
    return piece;
  };
  const store = (key, piece) => {
    const { pieces, version } = memory.known;
    pieces.set(key, [{ ...piece, version }, ...pieces.get(key) ?? []].slice(0, 4));
  };
  // Of what the processor carries from one piece to the next, these can change
  // a letter of the next: found by swapping each for an earlier value.
  const CARRIED = ["date_object", "date_collapse_at", "dateparts", "use_cite_group_delimiter", "have_collapsed", "term_predecessor", "last_rendered_name", "disambig_override"];
  const carried = ({ tmp }) => JSON.stringify([[...new Set(tmp.donesies)], ...CARRIED.map((name) => tmp[name] || false)]);
  const carry = ({ tmp }, state) => {
    const [donesies, ...values] = copy(state);
    tmp.donesies = donesies;
    CARRIED.forEach((name, index) => { tmp[name] = values[index]; });
  };
  const remembered = (engine, parts, write, after, again) => {
    const key = JSON.stringify(parts) + carried(engine);
    const known = find(key);
    if (known) {
      again(known.after);
      carry(engine, known.carried);
      return known.value;
    }
    const outer = reading;
    reading = [];
    try {
      const value = write();
      const kept = after();
      if (kept !== undefined) store(key, { value, after: kept, carried: carried(engine), reading });
      return value;
    } finally {
      outer?.push(...reading);
      reading = outer;
    }
  };
  // What the register says about a reference, as far as this style reads it.
  const registered = (engine, id) => {
    const record = engine.registry.registry[id];
    return record ? [record.disambig, memory.number && [record.seq, engine.bibliography_sort.tmp.citation_number_map?.[record.seq]], memory.notes && record["first-reference-note-number"]] : null;
  };
  const settle = (config, settled) => {
    for (const key of Object.keys(config)) delete config[key];
    return Object.assign(config, copy(settled));
  };

  // The initials of a name depend on the style and its language alone.
  const { initializeWith } = CSL.Util.Names;
  CSL.Util.Names.initializeWith = function (state, ...name) {
    if (memory?.engine !== state) return initializeWith.call(this, state, ...name);
    const { initials } = memory.known;
    const key = JSON.stringify(name);
    let known = initials.get(key);
    if (!known) {
      if (initials.size > 20000) initials.clear();
      initials.set(key, known = [initializeWith.call(this, state, ...name)]);
    }
    return known[0];
  };
  const { getAmbiguousCite, getSortKeys, getCitationCluster, getCite } = CSL;
  CSL.getAmbiguousCite = function (Item, disambig, visualForm, item) {
    const id = Item.id;
    if (memory?.engine !== this || !memory.numbers.has(id)) return getAmbiguousCite.call(this, Item, disambig, visualForm, item);
    const { tmp, registry } = this;
    const authors = registry.authorstrings, earlier = authors[id];
    const parts = ["cite", memory.numbers.get(id), disambig || null, Boolean(visualForm), registered(this, id), item?.locator, item?.label,
      Boolean(tmp.authorstring_request)];
    delete authors[id];
    const text = remembered(this, parts, () => getAmbiguousCite.call(this, Item, disambig, visualForm, item), () => ({
      settings: JSON.stringify(tmp.disambig_settings), most: tmp.names_max.mystack.slice(),
      count: tmp.disambiguate_count, highest: tmp.disambiguate_maxMax, author: authors[id],
    }), ({ settings, most, count, highest, author }) => {
      this.nameOutput = new CSL.NameOutput(this, Item);
      tmp.disambig_settings = settle(disambig || registry.registry[id]?.disambig || new CSL.AmbigConfig(), settings);
      tmp.disambig_request = false;
      tmp.names_max.clear();
      for (const value of most) tmp.names_max.push(value, CSL.LITERAL);
      tmp.disambiguate_count = count;
      tmp.disambiguate_maxMax = highest;
      tmp.area = tmp.root = "citation";
      tmp.just_looking = false;
      authors[id] = author;
    });
    authors[id] ??= earlier;
    return text;
  };
  CSL.getSortKeys = function (Item, kind) {
    const id = Item.id;
    // Sorting entries by their number also settles whether numbers count down.
    if (memory?.engine !== this || !memory.numbers.has(id) || memory.number && kind === "bibliography_sort") return getSortKeys.call(this, Item, kind);
    const parts = ["sort", kind, memory.numbers.get(id), registered(this, id)];
    return remembered(this, parts, () => getSortKeys.call(this, Item, kind).slice(), () => true, () => {
      this.nameOutput = new CSL.NameOutput(this, Item);
      this.tmp.disambig_request = false;
    }).slice();
  };
  CSL.getCitationCluster = function (list, citation) {
    if (memory?.engine !== this) return getCitationCluster.call(this, list, citation);
    const { tmp } = this;
    const read = (name) => !["sortkeys", "item", "id"].includes(name) && (memory.notes || !name.endsWith("reference-note-number"));
    const parts = ["citation", this.opt.mode, this.opt.development_extensions.throw_on_empty, remember.observed !== null,
      list.map(([{ id }, cite]) => [memory.numbers.get(id), registered(this, id), Object.entries(cite).filter(([name]) => read(name)).sort()])];
    const errors = tmp.citation_errors.length;
    return remembered(this, parts, () => getCitationCluster.call(this, list, citation), () => tmp.citation_errors.length > errors ? undefined : {
      settled: list.map(([{ id }]) => JSON.stringify(this.registry.registry[id].disambig)),
      observed: remember.observed?.read(),
    }, ({ settled, observed }) => {
      list.forEach(([{ id }], index) => settle(this.registry.registry[id].disambig, settled[index]));
      remember.observed?.write(observed);
    });
  };
  // The processor writes a bibliography entry in two steps: its parts, then
  // its text. A remembered entry puts one part there and answers its text.
  CSL.getCite = function (Item, ...rest) {
    const { tmp } = this;
    if (memory?.engine !== this || tmp.area !== "bibliography" || rest.length) return getCite.call(this, Item, ...rest);
    const { id } = Item;
    const key = JSON.stringify(["entry", this.opt.mode, memory.numbers.get(id), registered(this, id)]) + carried(this);
    const piece = find(key);
    if (piece) {
      entry = { piece };
      carry(this, piece.carried);
      this.output.append("x", "empty");
      return String(id);
    }
    const errors = tmp.bibliography_errors.length;
    reading = [];
    const result = getCite.call(this, Item);
    entry = { key: tmp.bibliography_errors.length > errors ? null : key, reading, carried: carried(this) };
    reading = null;
    return result;
  };
  const serialize = CSL.Output.Queue.prototype.string;
  CSL.Output.Queue.prototype.string = function (state, blobs, parent) {
    const result = serialize.call(this, state, blobs, parent);
    if (!entry || parent !== undefined || memory?.engine !== state) return result;
    const { piece, key, ...written } = entry;
    entry = null;
    if (piece) return [piece.value];
    if (key && result.length === 1 && typeof result[0] === "string") store(key, { ...written, value: result[0] });
    return result;
  };
  // `observed` also remembers what was seen while a citation was written.
  const remember = { begin, fill, end, observed: null };
  globalThis.__ibisRemember = remember;
})();
